use crate::docs::{self, Doc};
use crate::pdf::{self, Extras, Sheet, MAX_PDF_BYTES};
use crate::settings::{self, Row};
use crate::{address, bad, smtp};
use atlas_audit::{record, Actor, Entry};
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_reliability::Event;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use utoipa::ToSchema;
use uuid::Uuid;

/// Tries per message. The worker stops retrying after this many failures.
pub const MAX_ATTEMPTS: i32 = 5;
const MESSAGE_MAX: usize = 10_000;

/// What the dialog needs to open: the document, who it is for, and the defaults to edit.
#[derive(Debug, Serialize, ToSchema)]
pub struct EmailContext {
    /// E-mail is switched on and has a server.
    pub configured: bool,
    pub number: String,
    pub partner_name: String,
    /// The partner's address on file, to suggest in To. Nothing is sent to it unless the person keeps it and sends.
    pub to: Option<String>,
    pub subject: String,
    pub message: String,
    pub from_address: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SendEmailInput {
    /// `purchase_order`, `quotation`, `sales_order` or `customer_invoice`.
    pub doc_type: String,
    pub doc_id: Uuid,
    /// 1 to 5 addresses, typed or confirmed by the person sending.
    pub to: Vec<String>,
    /// 0 to 5 addresses.
    #[serde(default)]
    pub cc: Vec<String>,
    /// 1 to 200 characters, one line.
    pub subject: String,
    /// The covering note; up to 10000 characters. The document summary is added below it.
    pub message: String,
    /// Attach the document as a PDF, made now from the document as it stands. Default true.
    #[serde(default = "yes")]
    #[schema(default = true)]
    pub attach_pdf: bool,
}

fn yes() -> bool {
    true
}

/// Whether mail is waiting for a worker that is not running.
#[derive(Debug, Serialize, ToSchema)]
pub struct EmailStatus {
    /// Mail is queued and no worker has looked for work in the last 90 seconds (or ever).
    pub worker_waiting: bool,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct EmailMessage {
    pub id: Uuid,
    pub doc_type: String,
    pub doc_id: Uuid,
    pub doc_number: String,
    pub to_addresses: Vec<String>,
    pub cc_addresses: Vec<String>,
    pub subject: String,
    /// `queued` (waiting or retrying), `sent` or `failed`.
    pub status: String,
    pub attempts: i32,
    /// The latest error of a message that is not sent.
    pub last_error: Option<String>,
    pub created_by: Uuid,
    pub created_by_email: Option<String>,
    pub created_at: DateTime<Utc>,
    pub sent_at: Option<DateTime<Utc>>,
    /// The attached PDF's file name, if the mail has one.
    pub attachment_name: Option<String>,
    /// Its size in bytes.
    pub attachment_size: Option<i32>,
}

macro_rules! view {
    ($filter:literal) => {
        concat!(
            "SELECT m.id,
                CASE WHEN m.purchase_order_id IS NOT NULL THEN 'purchase_order' WHEN m.quotation_id IS NOT NULL THEN 'quotation'
                     WHEN m.sales_order_id IS NOT NULL THEN 'sales_order' ELSE 'customer_invoice' END AS doc_type,
                COALESCE(m.purchase_order_id, m.quotation_id, m.sales_order_id, m.customer_invoice_id) AS doc_id,
                m.doc_number, m.to_addresses, m.cc_addresses, m.subject,
                CASE WHEN a.sent_at IS NOT NULL THEN 'sent' WHEN a.final THEN 'failed' ELSE 'queued' END AS status,
                a.n AS attempts, CASE WHEN a.sent_at IS NULL THEN a.last_error END AS last_error,
                m.created_by, u.email AS created_by_email, m.created_at, a.sent_at, x.file_name AS attachment_name, x.size_bytes AS attachment_size
               FROM email_messages m
               LEFT JOIN email_attachments x ON x.tenant_id = m.tenant_id AND x.message_id = m.id
               JOIN users u ON u.tenant_id = m.tenant_id AND u.id = m.created_by
               LEFT JOIN LATERAL (
                 SELECT count(*)::int AS n, COALESCE(bool_or(final), false) AS final,
                        min(created_at) FILTER (WHERE outcome = 'sent') AS sent_at,
                        (array_agg(error ORDER BY attempt_no DESC) FILTER (WHERE outcome = 'failed'))[1] AS last_error
                   FROM email_attempts t WHERE t.tenant_id = m.tenant_id AND t.message_id = m.id) a ON true
              WHERE ", $filter, " ORDER BY m.created_at DESC, m.id LIMIT $2"
        )
    };
}

fn text_ok(v: &str, what: &str, max: usize, one_line: bool) -> Result<(), ApiError> {
    let allowed = |c: char| !c.is_control() || (!one_line && matches!(c, '\n' | '\r' | '\t'));
    if v.chars().count() > max || !v.chars().all(allowed) {
        return Err(bad(format!(
            "{what} must be at most {max} characters{}",
            if one_line { " on one line" } else { "" }
        )));
    }
    Ok(())
}

/// The audit-based hourly allowance: queued mails and test mails of this person in the last hour. The settings row is locked by
/// the caller, so two requests at once cannot both pass.
async fn within_limit(c: &mut PgConnection, user: Uuid, limit: i32) -> Result<(), ApiError> {
    let used: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE actor_user_id = $1 AND action IN ('email.queued', 'email.test_sent') AND created_at >= now() - interval '1 hour'",
    )
    .bind(user)
    .fetch_one(c)
    .await?;
    if used >= i64::from(limit) {
        return Err(ApiError::TooManyRequests);
    }
    Ok(())
}

/// Defaults for the dialog. The caller has checked `email.send` and the document's read permission.
pub async fn context(
    c: &mut PgConnection,
    doc_type: &str,
    doc_id: Uuid,
) -> Result<EmailContext, ApiError> {
    let d = docs::load(c, doc_type, doc_id).await?;
    let s = settings::load(c, false).await?;
    let sender = s
        .as_ref()
        .and_then(|s| s.from_name.clone())
        .unwrap_or_default();
    Ok(EmailContext {
        configured: s.as_ref().is_some_and(|s| s.enabled && !s.host.is_empty()),
        subject: format!("{} {}", d.spec.label, d.number),
        message: format!(
            "Hello,\n\nPlease find {} {} below.\n\nKind regards{}{}",
            d.spec.label.to_lowercase(),
            d.number,
            if sender.is_empty() { "" } else { "\n" },
            sender
        ),
        from_address: s.map(|s| s.from_address).filter(|a| !a.is_empty()),
        number: d.number,
        partner_name: d.partner_name,
        to: d.partner_email,
    })
}

/// Queues one message: the row, the outbox event and the audit entry commit together with the caller's transaction.
/// Needs the caller to hold `email.send` and the document's read permission (checked by the HTTP layer).
pub async fn queue(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    i: SendEmailInput,
    extras: Extras,
) -> Result<EmailMessage, ApiError> {
    let to = address::parse_list(&i.to, "To", 5)?;
    let cc = address::parse_list(&i.cc, "Cc", 5)?;
    if to.is_empty() {
        return Err(bad("add at least one recipient"));
    }
    let subject = i.subject.trim().to_string();
    if subject.is_empty() {
        return Err(bad("a subject is required"));
    }
    text_ok(&subject, "subject", 200, true)?;
    text_ok(&i.message, "message", MESSAGE_MAX, false)?;
    let s = settings::load(c, true)
        .await?
        .filter(|s| s.enabled && !s.host.is_empty());
    let Some(s) = s else {
        return Err(ApiError::Conflict(
            "e-mail is not set up for this organisation (an administrator does it in Administration > E-mail)".into(),
        ));
    };
    within_limit(c, actor.user_id, s.user_hourly_limit).await?;
    let d: Doc = docs::load(c, &i.doc_type, i.doc_id).await?;
    // The PDF is made now and stored with the message: what is sent is the document as it was when it was queued.
    let pdf = if i.attach_pdf {
        if d.too_many_lines {
            return Err(bad(
                "this document has more than 2000 lines, too many for a PDF; send it without the PDF",
            ));
        }
        let sheet = Sheet::new(&d, extras);
        let bytes = tokio::task::spawn_blocking(move || pdf::build(&sheet))
            .await
            .map_err(|e| ApiError::Internal(e.to_string()))?
            .map_err(ApiError::Internal)?;
        if bytes.len() > MAX_PDF_BYTES {
            return Err(bad(format!(
                "the PDF is {:.1} MB, over the {} MB limit; send the e-mail without the PDF",
                bytes.len() as f64 / 1_048_576.0,
                MAX_PDF_BYTES / 1_048_576
            )));
        }
        Some((file_name(d.spec.label, &d.number), bytes))
    } else {
        None
    };
    let body = format!("{}\n\n--\n{}", i.message.trim_end(), d.summary);
    let col = d.spec.column;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO email_messages (tenant_id, purchase_order_id, quotation_id, sales_order_id, customer_invoice_id, doc_number, to_addresses, cc_addresses, subject, body, created_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
    )
    .bind((col == "purchase_order_id").then_some(i.doc_id))
    .bind((col == "quotation_id").then_some(i.doc_id))
    .bind((col == "sales_order_id").then_some(i.doc_id))
    .bind((col == "customer_invoice_id").then_some(i.doc_id))
    .bind(&d.number)
    .bind(&to)
    .bind(&cc)
    .bind(&subject)
    .bind(&body)
    .bind(actor.user_id)
    .fetch_one(&mut *c)
    .await?;
    if let Some((name, bytes)) = &pdf {
        sqlx::query(
            "INSERT INTO email_attachments (tenant_id, message_id, file_name, content_type, size_bytes, bytes)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, 'application/pdf', $3, $4)",
        )
        .bind(id)
        .bind(name)
        .bind(bytes.len() as i32)
        .bind(bytes)
        .execute(&mut *c)
        .await?;
    }
    // The event carries only the id: the worker reads the message (and the password) itself.
    atlas_reliability::enqueue(
        c,
        "email.send",
        "email_message",
        id,
        json!({ "message_id": id }),
    )
    .await?;
    record(
        c,
        Entry {
            actor: Some(actor.user_id),
            action: "email.queued",
            entity_type: d.spec.kind,
            entity_id: Some(i.doc_id),
            request_id: Some(actor.request_id),
            metadata: json!({ "message_id": id, "document": d.number, "recipients": to.len() + cc.len(), "pdf_bytes": pdf.as_ref().map(|p| p.1.len()) }),
        },
    )
    .await?;
    one(c, id).await
}

/// `Purchase-order-PO-000001.pdf`: anything outside letters, digits, dot, dash and underscore becomes a dash, so a number such
/// as `INV/2026/7` or one with a line break cannot reach a header.
fn file_name(label: &str, number: &str) -> String {
    let safe: String = format!("{label}-{number}")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .take(110)
        .collect();
    format!("{safe}.pdf")
}

/// Mail is queued and no worker has drained the outbox for 90 seconds: the screens show a warning.
pub async fn status(c: &mut PgConnection) -> Result<EmailStatus, ApiError> {
    let worker_waiting: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM email_messages m WHERE NOT EXISTS
                 (SELECT 1 FROM email_attempts t WHERE t.tenant_id = m.tenant_id AND t.message_id = m.id AND (t.outcome = 'sent' OR t.final)))
            AND COALESCE((SELECT last_drain_at FROM worker_heartbeat), '-infinity') < now() - interval '90 seconds'",
    )
    .fetch_one(c)
    .await?;
    Ok(EmailStatus { worker_waiting })
}

/// The worker calls this as it loops: it records that someone is looking for work.
pub async fn heartbeat(pool: &PgPool) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET LOCAL ROLE atlas_worker")
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO worker_heartbeat (id, last_drain_at) VALUES (true, now())
         ON CONFLICT (id) DO UPDATE SET last_drain_at = now()",
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

async fn one(c: &mut PgConnection, id: Uuid) -> Result<EmailMessage, ApiError> {
    sqlx::query_as(view!("m.id = $1"))
        .bind(id)
        .bind(1_i64)
        .fetch_optional(c)
        .await?
        .ok_or(ApiError::NotFound("message"))
}

/// Newest first. With a document: that document's messages (the caller needs `email.send` and its read permission); without:
/// the whole organisation's log (the caller needs `email.manage`). The HTTP layer decides which.
pub async fn list(
    c: &mut PgConnection,
    doc_id: Option<Uuid>,
    limit: i64,
) -> Result<Vec<EmailMessage>, ApiError> {
    Ok(sqlx::query_as(view!(
        "($1::uuid IS NULL OR COALESCE(m.purchase_order_id, m.quotation_id, m.sales_order_id, m.customer_invoice_id) = $1)"
    ))
    .bind(doc_id)
    .bind(limit.clamp(1, 200))
    .fetch_all(c)
    .await?)
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct EmailTestInput {
    /// Where to send the test. The person types it; it is never filled in by the server.
    pub to: String,
}

/// The real answer of the mail server.
#[derive(Debug, Serialize, ToSchema)]
pub struct EmailTestResult {
    pub ok: bool,
    /// The server's reason when it failed.
    pub error: Option<String>,
}

fn config(s: &Row) -> Result<smtp::Config, ApiError> {
    let from = address::parse(&s.from_address, "from address")?;
    Ok(smtp::Config {
        host: s.host.clone(),
        port: u16::try_from(s.port).map_err(|_| bad("port"))?,
        security: s.security.clone(),
        username: s.username.clone(),
        password: s.password.clone(),
        from: lettre::message::Mailbox::new(s.from_name.clone(), from),
        reply_to: s
            .reply_to
            .as_deref()
            .map(|r| address::parse(r, "reply-to"))
            .transpose()?,
    })
}

/// Sends a short test message with the saved settings and reports what the server said. The attempt is audited before it is made
/// (it counts toward the hourly allowance) and its result after. No transaction is open while the network is used.
pub async fn send_test(
    pool: &PgPool,
    tenant: Uuid,
    actor: &Actor<'_>,
    i: EmailTestInput,
) -> Result<EmailTestResult, ApiError> {
    let to = address::parse(&i.to, "test recipient")?.to_string();
    let mut tx = begin_tenant(pool, tenant).await?;
    let s = settings::load(&mut tx, true)
        .await?
        .filter(|s| !s.host.is_empty());
    let Some(s) = s else {
        return Err(bad("save the server settings first"));
    };
    within_limit(&mut tx, actor.user_id, s.user_hourly_limit).await?;
    let entry = |action, metadata| Entry {
        actor: Some(actor.user_id),
        action,
        entity_type: "email_settings",
        entity_id: None,
        request_id: Some(actor.request_id),
        metadata,
    };
    record(&mut tx, entry("email.test_sent", json!({ "host": s.host }))).await?;
    tx.commit().await?;
    let cfg = config(&s)?;
    let msg = smtp::build(
        &cfg,
        Uuid::new_v4(),
        &[to],
        &[],
        "Atlas e-mail test",
        "This is a test message from Atlas. If you can read it, the e-mail settings work.\n",
        None,
    )
    .map_err(ApiError::Internal)?;
    let out = smtp::send(&cfg, msg).await;
    let mut tx = begin_tenant(pool, tenant).await?;
    record(
        &mut tx,
        entry(
            "email.test_result",
            json!({ "ok": out.is_ok(), "error": out.as_ref().err().map(|e| e.text.clone()) }),
        ),
    )
    .await?;
    tx.commit().await?;
    Ok(EmailTestResult {
        ok: out.is_ok(),
        error: out.err().map(|e| e.text),
    })
}

type Msg = (Vec<String>, Vec<String>, String, String);

/// The worker's step for an `email.send` event. Safe to run twice: a message that is sent (or finally failed) is left alone.
/// A transient failure returns `Err`, so the outbox retries it later; a permanent one, or the last allowed try, is recorded as
/// final and returns `Ok`. A crash between the mail server accepting the message and the record below can send it twice (the
/// Message-ID is the same both times); that is the cost of at-least-once delivery.
pub async fn deliver(pool: &PgPool, event: &Event) -> Result<(), String> {
    let e = |e: &dyn std::fmt::Display| e.to_string();
    let id = event.payload["message_id"]
        .as_str()
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| format!("event {} has no message_id", event.id))?;
    let mut tx = begin_tenant(pool, event.tenant_id)
        .await
        .map_err(|x| e(&x))?;
    let done: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM email_attempts WHERE message_id = $1 AND (outcome = 'sent' OR final))",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|x| e(&x))?;
    if done {
        return Ok(());
    }
    let tried: i32 =
        sqlx::query_scalar("SELECT count(*)::int FROM email_attempts WHERE message_id = $1")
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .map_err(|x| e(&x))?;
    let m: Msg = sqlx::query_as(
        "SELECT to_addresses, cc_addresses, subject, body FROM email_messages WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|x| e(&x))?;
    let pdf: Option<(String, Vec<u8>)> =
        sqlx::query_as("SELECT file_name, bytes FROM email_attachments WHERE message_id = $1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|x| e(&x))?;
    let settings = settings::load(&mut tx, false).await.map_err(|x| e(&x))?;
    tx.commit().await.map_err(|x| e(&x))?;

    let attempt = tried + 1;
    let sent: Result<(), smtp::SendError> =
        match settings.filter(|s| s.enabled && !s.host.is_empty()) {
            None => Err(smtp::SendError {
                permanent: true,
                text: "e-mail is switched off or not set up".into(),
            }),
            Some(s) => match config(&s).map_err(|x| e(&x)).and_then(|cfg| {
                smtp::build(
                    &cfg,
                    id,
                    &m.0,
                    &m.1,
                    &m.2,
                    &m.3,
                    pdf.as_ref().map(|p| (p.0.as_str(), p.1.as_slice())),
                )
                .map(|msg| (cfg, msg))
            }) {
                Err(text) => Err(smtp::SendError {
                    permanent: true,
                    text,
                }),
                Ok((cfg, msg)) => smtp::send(&cfg, msg).await,
            },
        };
    let (outcome, last, error) = match &sent {
        Ok(()) => ("sent", false, None),
        Err(x) => (
            "failed",
            x.permanent || attempt >= MAX_ATTEMPTS,
            Some(x.text.clone()),
        ),
    };
    let mut tx = begin_tenant(pool, event.tenant_id)
        .await
        .map_err(|x| e(&x))?;
    sqlx::query(
        "INSERT INTO email_attempts (tenant_id, message_id, attempt_no, outcome, final, error)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(attempt)
    .bind(outcome)
    .bind(last)
    .bind(&error)
    .execute(&mut *tx)
    .await
    .map_err(|x| e(&x))?;
    tx.commit().await.map_err(|x| e(&x))?;
    match error {
        Some(text) if !last => Err(text),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::file_name;

    #[test]
    fn the_file_name_holds_only_safe_characters() {
        assert_eq!(file_name("Invoice", "INV/2026/7"), "Invoice-INV-2026-7.pdf");
        let n = file_name("Purchase order", "PO\r\nBcc: x@y.z\"; ..");
        assert!(
            n.chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)),
            "{n}"
        );
        assert!(file_name("Invoice", &"9".repeat(500)).len() <= 114);
    }
}
