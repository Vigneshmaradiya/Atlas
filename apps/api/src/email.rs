//! HTTP layer for e-mailing documents (ADR 0039). EmailSettings and the organisation-wide log need `email.manage`. Sending, the dialog's
//! defaults and one document's sent list need `email.send` and the document's own read permission. The rules and delivery live in
//! `atlas_email`; nothing here reads a request's text into a mail header.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiQuery};
use crate::idempotency::{Begin, IdemJson};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_email::{
    EmailContext, EmailMessage, EmailSettings, EmailSettingsInput, EmailTestInput, EmailTestResult,
    SendEmailInput,
};
use atlas_errors::ApiError;
use axum::{extract::State, http::StatusCode, Extension, Json};
use serde::Deserialize;
use uuid::Uuid;

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct DocParams {
    /// `purchase_order`, `quotation`, `sales_order` or `customer_invoice`.
    pub doc_type: String,
    pub doc_id: Uuid,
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
    Ok(Json(
        atlas_email::context(&mut tx, &p.doc_type, p.doc_id).await?,
    ))
}

/// Queues an e-mail about a document. The mail body is a plain-text summary built from the document plus the message given; no
/// PDF is attached. Delivery happens in the worker (status `queued`, then `sent` or `failed`). Send an `Idempotency-Key` per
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
    let out = atlas_email::queue(&mut tx, &actor, body).await?;
    let res = idem.finish(&mut tx, StatusCode::ACCEPTED, &out).await?;
    tx.commit().await?;
    Ok(res)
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
        atlas_email::list(&mut tx, p.doc_id, p.limit.unwrap_or(100)).await?,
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
            Err(ApiError::Forbidden)
        ));
        assert!(matches!(
            may_send(&user(&["email.send", "quotation.read"]), "purchase_order"),
            Err(ApiError::Forbidden)
        ));
        // Managing the settings is not sending.
        assert!(matches!(
            may_send(
                &user(&["email.manage", "purchase_order.read"]),
                "purchase_order"
            ),
            Err(ApiError::Forbidden)
        ));
        assert!(matches!(
            may_send(&user(&["email.send"]), "journal"),
            Err(ApiError::Validation(_))
        ));
    }

    #[test]
    fn every_mailable_document_type_maps_to_a_known_read_permission() {
        for s in atlas_email::SPECS.iter() {
            assert!(s.read.ends_with(".read"), "{}", s.kind);
        }
    }
}
