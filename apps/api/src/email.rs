//! HTTP layer for e-mailing documents (ADR 0039). EmailSettings and the organisation-wide log need `email.manage`. Sending, the dialog's
//! defaults and one document's sent list need `email.send` and the document's own read permission. The rules and delivery live in
//! `atlas_email`; nothing here reads a request's text into a mail header.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiQuery};
use crate::idempotency::{Begin, IdemJson};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_email::{
    EmailContext, EmailMessage, EmailSettings, EmailSettingsInput, EmailStatus, EmailTestInput,
    EmailTestResult, Extras, Letterhead, SendEmailInput, Signer, StatementData, StatementLine,
    StatementRange,
};
use atlas_errors::ApiError;
use axum::{extract::State, http::StatusCode, Extension, Json};
use serde::Deserialize;
use sqlx::PgConnection;
use uuid::Uuid;

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct DocParams {
    /// `purchase_order`, `quotation`, `sales_order`, `customer_invoice` or `supplier_statement` (then `doc_id` is the supplier).
    pub doc_type: String,
    pub doc_id: Uuid,
    /// For `supplier_statement`: the company, currency and period of the statement (all four are required then).
    pub company_id: Option<Uuid>,
    pub currency: Option<String>,
    pub from: Option<chrono::NaiveDate>,
    pub to: Option<chrono::NaiveDate>,
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct LogParams {
    /// With `doc_id`: that document's messages. Without both: the organisation's log (needs `email.manage`).
    pub doc_type: Option<String>,
    pub doc_id: Option<Uuid>,
    /// 1 to 200, default 100.
    pub limit: Option<i64>,
}

/// The caller may e-mail this kind of document: `email.send` plus the permission to see it.
fn may_send(user: &AuthUser, doc_type: &str) -> Result<(), ApiError> {
    user.require("email.send", Scope::Tenant)?;
    user.require(atlas_email::spec(doc_type)?.read, Scope::Tenant)
}

/// The supplier's statement for the dialog and the mail: computed by the finance crate under the caller's tenant (so another
/// organisation's supplier is a 404), then handed over as plain text. `None` for every other kind of document.
async fn statement_data(
    c: &mut PgConnection,
    doc_type: &str,
    id: Uuid,
    r: Option<StatementRange>,
) -> Result<Option<StatementData>, ApiError> {
    if doc_type != "supplier_statement" {
        return Ok(None);
    }
    let r = r.ok_or_else(|| {
        ApiError::Validation("give the statement's company, currency and period".into())
    })?;
    let currency = r.currency.trim().to_ascii_uppercase();
    if currency.len() != 3 || !currency.chars().all(|c| c.is_ascii_uppercase()) {
        return Err(ApiError::Validation(
            "currency must be 3 letters, for example INR".into(),
        ));
    }
    let st = atlas_finance::payments::statement(
        c,
        id,
        &atlas_finance::payments::StatementParams {
            company_id: r.company_id,
            currency,
            from: r.from,
            to: r.to,
        },
    )
    .await?;
    Ok(Some(StatementData {
        currency: st.currency,
        from: st.from.to_string(),
        to: st.to.to_string(),
        opening: st.opening_balance.to_string(),
        closing: st.closing_balance.to_string(),
        lines: st
            .lines
            .into_iter()
            .map(|l| StatementLine {
                date: l.date.to_string(),
                kind: l.kind,
                number: l.number,
                reference: l.reference,
                amount: l.amount.to_string(),
                balance: l.balance.to_string(),
            })
            .collect(),
    }))
}

/// (user, name, roles, action, when, has a picture)
type Trail = (
    Uuid,
    String,
    Vec<String>,
    String,
    chrono::DateTime<chrono::Utc>,
    bool,
);

/// What the PDF needs from the crates that know it: the letterhead (branding, logo) and the document's real signers with
/// their signature images, exactly the people the print sheet shows. A missing logo or signature just leaves that part out.
async fn extras(c: &mut PgConnection, doc_type: &str, id: Uuid) -> Result<Extras, ApiError> {
    use atlas_administration::signature::{self, DocKind};
    let b = atlas_organisation::branding::get(c).await?;
    let logo = if b.has_logo {
        Some(atlas_organisation::branding::logo(c).await?.1)
    } else {
        None
    };
    let name = if b.legal_name.is_empty() {
        sqlx::query_scalar("SELECT name FROM tenants WHERE id = NULLIF(current_setting('app.tenant_id', true), '')::uuid")
            .fetch_one(&mut *c)
            .await?
    } else {
        b.legal_name
    };
    let trail: Vec<Trail> = match doc_type {
        // A statement is not signed.
        "supplier_statement" => vec![],
        "purchase_order" => {
            let s = atlas_procurement::approvals::signers(c, id).await?;
            std::iter::once(("prepared", s.prepared))
                .chain(s.authorised.into_iter().map(|a| ("approved", a)))
                .map(|(a, p)| {
                    (
                        p.user_id,
                        p.name,
                        vec![],
                        a.to_string(),
                        p.at,
                        p.has_signature,
                    )
                })
                .collect()
        }
        other => {
            let k = match other {
                "quotation" => DocKind::Quotation,
                "sales_order" => DocKind::SalesOrder,
                _ => DocKind::CustomerInvoice,
            };
            signature::document_signers(c, k, id)
                .await?
                .signers
                .into_iter()
                .map(|p| (p.user_id, p.name, p.roles, p.action, p.at, p.has_signature))
                .collect()
        }
    };
    let mut signers = vec![];
    for (user, name, roles, action, at, has) in trail {
        let image = if has {
            signature::get(c, user).await?.map(|g| g.1)
        } else {
            None
        };
        signers.push(Signer {
            action,
            name,
            roles,
            at,
            image,
        });
    }
    Ok(Extras {
        statement: None,
        letterhead: Some(Letterhead {
            name,
            address: b.address_lines,
            tax_number: b.tax_number,
            footer: b.footer_text,
            accent: b.accent_colour,
            terms: b.doc_texts.get(doc_type).cloned(),
            logo,
        }),
        signers,
    })
}

/// The organisation's SMTP settings. The password is never returned. Needs `email.manage`.
#[utoipa::path(get, path = "/email/settings", operation_id = "get_email_settings", security(("bearer" = [])), responses(
    (status = 200, body = EmailSettings), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn get_settings(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<EmailSettings>, ApiError> {
    user.require("email.manage", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_email::get_settings(&mut tx).await?))
}

/// Replaces the SMTP settings. An empty password keeps the stored one. Needs `email.manage`.
#[utoipa::path(put, path = "/email/settings", operation_id = "put_email_settings", security(("bearer" = [])), request_body = EmailSettingsInput, responses(
    (status = 200, body = EmailSettings), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn put_settings(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<EmailSettingsInput>,
) -> Result<Json<EmailSettings>, ApiError> {
    user.authorize(&s, &rid.0, "email.manage", Scope::Tenant, "email.settings")
        .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let out = atlas_email::put_settings(&mut tx, &actor, body).await?;
    tx.commit().await?;
    Ok(Json(out))
}

/// Sends a test message to the address given, with the saved settings, and returns the mail server's real answer
/// (`ok: false` with its reason when it refused or could not be reached). Needs `email.manage`; counts toward the hourly limit.
#[utoipa::path(post, path = "/email/test", operation_id = "send_test_email", security(("bearer" = [])), request_body = EmailTestInput, responses(
    (status = 200, body = EmailTestResult), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody), (status = 429, body = ErrorBody)))]
pub async fn test(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<EmailTestInput>,
) -> Result<Json<EmailTestResult>, ApiError> {
    user.authorize(&s, &rid.0, "email.manage", Scope::Tenant, "email.test")
        .await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    Ok(Json(
        atlas_email::send_test(&s.pool, user.tenant_id, &actor, body).await?,
    ))
}

/// What the Email dialog opens with: the partner's address to suggest, a subject and a message to edit, and whether e-mail is set up.
/// Needs `email.send` and the document's read permission.
#[utoipa::path(get, path = "/email/context", operation_id = "get_email_context", security(("bearer" = [])), params(DocParams), responses(
    (status = 200, body = EmailContext), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn context(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<DocParams>,
) -> Result<Json<EmailContext>, ApiError> {
    may_send(&user, &p.doc_type)?;
    let mut tx = s.tenant_tx(&user).await?;
    let range = match (p.company_id, p.currency, p.from, p.to) {
        (Some(company_id), Some(currency), Some(from), Some(to)) => Some(StatementRange {
            company_id,
            currency,
            from,
            to,
        }),
        _ => None,
    };
    let statement = statement_data(&mut tx, &p.doc_type, p.doc_id, range).await?;
    // The warning about characters the PDF font cannot draw reads the same sheet the PDF is made from.
    let x = Extras {
        statement,
        ..extras(&mut tx, &p.doc_type, p.doc_id).await?
    };
    Ok(Json(
        atlas_email::context(&mut tx, &p.doc_type, p.doc_id, x).await?,
    ))
}

/// Queues an e-mail about a document. The mail body is a plain-text summary built from the document plus the message given, and
/// (unless `attach_pdf` is false) the document as a PDF, made now and kept with the message (ADR 0041; 422 if it is over
/// 5 MB or has more than 2000 lines). Delivery happens in the worker (status `queued`, then `sent` or `failed`). Send an `Idempotency-Key` per
/// dialog so a double click or retry does not send twice. Needs `email.send` and the document's read permission. 429 past the hourly limit.
#[utoipa::path(post, path = "/email/messages", operation_id = "send_email", security(("bearer" = [])),
    params(("Idempotency-Key" = Option<String>, Header, description = "Optional, 1-64 characters: letters, digits, _ . : -. The same key within 24 hours returns the first answer instead of sending again")),
    request_body = SendEmailInput, responses(
    (status = 202, body = EmailMessage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody), (status = 429, body = ErrorBody)))]
pub async fn send(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    IdemJson(body, idem): IdemJson<SendEmailInput>,
) -> Result<axum::response::Response, ApiError> {
    may_send(&user, &body.doc_type).inspect_err(
        |_| tracing::warn!(user = %user.user_id, "e-mail refused: missing permission"),
    )?;
    let mut tx = s.tenant_tx(&user).await?;
    let idem = match idem.begin(&mut tx).await? {
        Begin::Run(i) => i,
        Begin::Replay(r) => return Ok(r),
    };
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let mut x = if body.attach_pdf {
        extras(&mut tx, &body.doc_type, body.doc_id).await?
    } else {
        Extras::default()
    };
    x.statement =
        statement_data(&mut tx, &body.doc_type, body.doc_id, body.statement.clone()).await?;
    let out = atlas_email::queue(&mut tx, &actor, body, x).await?;
    let res = idem.finish(&mut tx, StatusCode::ACCEPTED, &out).await?;
    tx.commit().await?;
    Ok(res)
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct ResendInput {
    /// The e-mail to send again (from the Sent e-mails list).
    pub message_id: Uuid,
}

/// Sends an e-mail again: queues a new message with the same recipients, subject, text and PDF attachment as the one given, which
/// must be `sent` or `failed`. Send an `Idempotency-Key` per click so a double click queues one mail. Needs `email.send` and the
/// read permission of the original's document type. 409 while the original is still waiting; 429 past the hourly limit.
#[utoipa::path(post, path = "/email/messages/resend", operation_id = "resend_email", security(("bearer" = [])),
    params(("Idempotency-Key" = Option<String>, Header, description = "Optional, 1-64 characters: letters, digits, _ . : -. The same key within 24 hours returns the first answer instead of sending again")),
    request_body = ResendInput, responses(
    (status = 202, body = EmailMessage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody), (status = 429, body = ErrorBody)))]
pub async fn resend(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    IdemJson(body, idem): IdemJson<ResendInput>,
) -> Result<axum::response::Response, ApiError> {
    user.require("email.send", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    let original = atlas_email::message(&mut tx, body.message_id).await?;
    may_send(&user, &original.doc_type).inspect_err(
        |_| tracing::warn!(user = %user.user_id, "e-mail resend refused: missing permission"),
    )?;
    let idem = match idem.begin(&mut tx).await? {
        Begin::Run(i) => i,
        Begin::Replay(r) => return Ok(r),
    };
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let out = atlas_email::resend(&mut tx, &actor, body.message_id).await?;
    let res = idem.finish(&mut tx, StatusCode::ACCEPTED, &out).await?;
    tx.commit().await?;
    Ok(res)
}

/// Whether mail is queued while no worker has looked for work lately, so the screen can say the sending is not running.
/// Needs `email.send` or `email.manage`.
#[utoipa::path(get, path = "/email/status", operation_id = "get_email_status", security(("bearer" = [])), responses(
    (status = 200, body = EmailStatus), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn status(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<EmailStatus>, ApiError> {
    user.require("email.send", Scope::Tenant)
        .or_else(|_| user.require("email.manage", Scope::Tenant))?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_email::status(&mut tx).await?))
}

/// Sent e-mails, newest first: one document's (`doc_type` and `doc_id`; needs `email.send` and the document's read permission) or the
/// whole organisation's (needs `email.manage`).
#[utoipa::path(get, path = "/email/messages", operation_id = "list_emails", security(("bearer" = [])), params(LogParams), responses(
    (status = 200, body = Vec<EmailMessage>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn list(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<LogParams>,
) -> Result<Json<Vec<EmailMessage>>, ApiError> {
    match (&p.doc_type, p.doc_id) {
        (Some(t), Some(_)) => may_send(&user, t)?,
        (None, None) => user.require("email.manage", Scope::Tenant)?,
        _ => {
            return Err(ApiError::Validation(
                "give both doc_type and doc_id, or neither".into(),
            ))
        }
    }
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_email::list(
            &mut tx,
            p.doc_type.as_deref().zip(p.doc_id),
            p.limit.unwrap_or(100),
        )
        .await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(perms: &[&str]) -> AuthUser {
        AuthUser {
            user_id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            permissions: perms.iter().map(|p| p.to_string()).collect(),
        }
    }

    #[test]
    fn sending_needs_email_send_and_the_documents_own_read_permission() {
        assert!(may_send(
            &user(&["email.send", "purchase_order.read"]),
            "purchase_order"
        )
        .is_ok());
        // Read access alone, or sending without seeing that kind of document, is refused.
        assert!(matches!(
            may_send(&user(&["purchase_order.read"]), "purchase_order"),
            Err(ApiError::MissingPermission(_))
        ));
        assert!(matches!(
            may_send(&user(&["email.send", "quotation.read"]), "purchase_order"),
            Err(ApiError::MissingPermission(_))
        ));
        // Managing the settings is not sending.
        assert!(matches!(
            may_send(
                &user(&["email.manage", "purchase_order.read"]),
                "purchase_order"
            ),
            Err(ApiError::MissingPermission(_))
        ));
        assert!(matches!(
            may_send(&user(&["email.send"]), "journal"),
            Err(ApiError::Validation(_))
        ));
    }

    #[test]
    fn a_supplier_statement_needs_email_send_and_the_permission_to_see_the_statement() {
        // The same permission the statement itself needs (finance.read), nothing looser.
        assert!(may_send(&user(&["email.send", "finance.read"]), "supplier_statement").is_ok());
        for perms in [
            &["email.send"][..],
            &["finance.read"],
            &["email.send", "purchase_order.read"],
            &["email.manage", "finance.read"],
        ] {
            assert!(
                matches!(
                    may_send(&user(perms), "supplier_statement"),
                    Err(ApiError::MissingPermission(_))
                ),
                "{perms:?}"
            );
        }
    }

    #[test]
    fn every_mailable_document_type_maps_to_a_known_read_permission() {
        for s in atlas_email::SPECS.iter() {
            assert!(s.read.ends_with(".read"), "{}", s.kind);
        }
    }
}
