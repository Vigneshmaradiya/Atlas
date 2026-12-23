//! The organisation's SMTP account. The password is write-only: no response, audit entry or log carries it.
use crate::{address, bad};
use atlas_ai::Vault;
use atlas_audit::{record, Actor, Entry};
use atlas_errors::ApiError;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(sqlx::FromRow)]
pub(crate) struct Row {
    pub enabled: bool,
    pub host: String,
    pub port: i32,
    pub security: String,
    pub username: Option<String>,
    /// Sealed (`v1:...`) when `password_sealed`; otherwise a password saved before sealing existed, used as it is until it is sealed.
    pub password: Option<String>,
    pub password_sealed: bool,
    pub from_name: Option<String>,
    pub from_address: String,
    pub reply_to: Option<String>,
    pub user_hourly_limit: i32,
}

macro_rules! cols {
    () => {
        "enabled, host, port, security, username, password, password_sealed, from_name, from_address, reply_to, user_hourly_limit"
    };
}

const CANNOT_STORE: &str = "storing an e-mail password needs ATLAS_SECRETS_KEY on the server (64 hex characters, for example from `openssl rand -hex 32`); ask whoever runs Atlas to set it, or leave the password empty if your mail server needs none";
pub(crate) const CANNOT_READ: &str = "the saved e-mail password cannot be read: ATLAS_SECRETS_KEY is missing or has changed on the server (the worker needs it too). Put the original key back, or save the password again in Administration > E-mail";

/// The password to log in with. Never logged: the text of an error holds no secret.
pub(crate) fn password(tenant: Uuid, r: &Row) -> Result<Option<String>, &'static str> {
    match (&r.password, r.password_sealed) {
        (None, _) => Ok(None),
        (Some(p), false) => Ok(Some(p.clone())),
        (Some(p), true) => Vault::from_env()
            .and_then(|v| v.open(tenant, p))
            .map(Some)
            .map_err(|_| CANNOT_READ),
    }
}

/// Seals a password saved before sealing existed, in the caller's transaction (which must commit), with an audit entry.
/// Without a server secret it does nothing: the old password keeps working. Compare-and-set, so two workers cannot clash.
pub(crate) async fn seal_legacy(
    c: &mut PgConnection,
    tenant: Uuid,
    r: &mut Row,
) -> Result<(), ApiError> {
    let (Some(old), false) = (r.password.clone(), r.password_sealed) else {
        return Ok(());
    };
    let Ok(sealed) = Vault::from_env().and_then(|v| v.seal(tenant, &old)) else {
        return Ok(());
    };
    // In a savepoint: if sealing fails for any reason the old password keeps working, mail is never stalled by it, and the next
    // use tries again.
    let mut sp = sqlx::Connection::begin(&mut *c).await?;
    let done: Result<bool, sqlx::Error> = async {
        let n = sqlx::query(
            "UPDATE email_settings SET password = $1, password_sealed = true WHERE tenant_id = $2 AND NOT password_sealed AND password = $3",
        )
        .bind(&sealed)
        .bind(tenant)
        .bind(&old)
        .execute(&mut *sp)
        .await?
        .rows_affected();
        if n == 1 {
            record(
                &mut sp,
                Entry {
                    actor: None,
                    action: "email.password_sealed",
                    entity_type: "email_settings",
                    entity_id: None,
                    request_id: None,
                    metadata: json!({}),
                },
            )
            .await?;
        }
        Ok(n == 1)
    }
    .await;
    match done {
        Ok(changed) => {
            sp.commit().await?;
            if changed {
                (r.password, r.password_sealed) = (Some(sealed), true);
            }
        }
        Err(e) => {
            tracing::warn!(error = %e, "could not seal the e-mail password; it stays as it was and sealing is retried later");
            sp.rollback().await?;
        }
    }
    Ok(())
}

/// What the API returns. The password is never returned; `password_set` says whether one is stored.
#[derive(Debug, Serialize, ToSchema)]
pub struct EmailSettings {
    pub enabled: bool,
    pub host: String,
    pub port: i32,
    /// `starttls` (usually port 587), `tls` (usually port 465) or `none` (only for a server on this machine).
    pub security: String,
    pub username: Option<String>,
    pub password_set: bool,
    /// Whether the server has `ATLAS_SECRETS_KEY`, which storing a password needs.
    pub secrets_key_configured: bool,
    pub from_name: Option<String>,
    pub from_address: String,
    pub reply_to: Option<String>,
    /// E-mails one person may queue per hour (test e-mails count too).
    pub user_hourly_limit: i32,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct EmailSettingsInput {
    pub enabled: bool,
    pub host: String,
    pub port: i32,
    pub security: String,
    /// Leave empty for a server without sign-in; the stored password is then removed.
    pub username: Option<String>,
    /// Empty or missing keeps the stored password. Stored encrypted; needs `ATLAS_SECRETS_KEY` on the server.
    pub password: Option<String>,
    pub from_name: Option<String>,
    pub from_address: String,
    pub reply_to: Option<String>,
    /// 1 to 1000.
    pub user_hourly_limit: i32,
}

pub(crate) async fn load(c: &mut PgConnection, lock: bool) -> Result<Option<Row>, sqlx::Error> {
    let sql = if lock {
        concat!("SELECT ", cols!(), " FROM email_settings WHERE tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid FOR UPDATE")
    } else {
        concat!("SELECT ", cols!(), " FROM email_settings WHERE tenant_id = NULLIF(current_setting('app.tenant_id', true), '')::uuid")
    };
    sqlx::query_as(sql).fetch_optional(c).await
}

pub async fn get_settings(c: &mut PgConnection) -> Result<EmailSettings, ApiError> {
    let r = load(c, false).await?.unwrap_or(Row {
        enabled: false,
        host: String::new(),
        port: 587,
        security: "starttls".into(),
        username: None,
        password: None,
        password_sealed: false,
        from_name: None,
        from_address: String::new(),
        reply_to: None,
        user_hourly_limit: 20,
    });
    Ok(EmailSettings {
        password_set: r.password.is_some(),
        secrets_key_configured: Vault::from_env().is_ok(),
        enabled: r.enabled,
        host: r.host,
        port: r.port,
        security: r.security,
        username: r.username,
        from_name: r.from_name,
        from_address: r.from_address,
        reply_to: r.reply_to,
        user_hourly_limit: r.user_hourly_limit,
    })
}

fn clean(s: &Option<String>) -> Option<String> {
    s.as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn no_control(v: &str, what: &str, max: usize) -> Result<(), ApiError> {
    if v.chars().count() > max || v.chars().any(char::is_control) {
        return Err(bad(format!(
            "{what} must be at most {max} characters and have no line breaks"
        )));
    }
    Ok(())
}

pub fn is_local_host(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}

/// Replaces the settings. Needs `email.manage` (checked by the HTTP layer). Audited; the audit entry never holds the password.
pub async fn put_settings(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    i: EmailSettingsInput,
) -> Result<EmailSettings, ApiError> {
    let host = i.host.trim().to_ascii_lowercase();
    if host.len() > 253
        || !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".-:".contains(c))
    {
        return Err(bad(
            "server must be a host name or address, for example smtp.example.com",
        ));
    }
    if !(1..=65535).contains(&i.port) {
        return Err(bad("port must be 1 to 65535"));
    }
    if !["starttls", "tls", "none"].contains(&i.security.as_str()) {
        return Err(bad("security must be starttls, tls or none"));
    }
    if i.security == "none" && !is_local_host(&host) {
        return Err(bad(
            "unencrypted mail is only allowed for a server on this machine (localhost); use starttls or tls",
        ));
    }
    if !(1..=1000).contains(&i.user_hourly_limit) {
        return Err(bad("per-person hourly limit must be 1 to 1000"));
    }
    let (username, password) = (clean(&i.username), i.password.filter(|p| !p.is_empty()));
    if let Some(u) = &username {
        no_control(u, "user name", 254)?;
    }
    if let Some(p) = &password {
        no_control(p, "password", 256)?;
    }
    let from_name = clean(&i.from_name);
    if let Some(n) = &from_name {
        no_control(n, "sender name", 100)?;
    }
    let from = address::parse(&i.from_address, "from address")?;
    let reply_to = match clean(&i.reply_to) {
        Some(r) => Some(address::parse(&r, "reply-to address")?.to_string()),
        None => None,
    };
    if i.enabled && host.is_empty() {
        return Err(bad("a server is required to switch e-mail on"));
    }
    let tenant: Uuid =
        sqlx::query_scalar("SELECT NULLIF(current_setting('app.tenant_id', true), '')::uuid")
            .fetch_one(&mut *c)
            .await?;
    // A new password is stored sealed or not at all: never as typed.
    let sealed = match &password {
        Some(p) => Some(
            Vault::from_env()
                .and_then(|v| v.seal(tenant, p))
                .map_err(|_| bad(CANNOT_STORE))?,
        ),
        None => None,
    };
    // Lock the row so two administrators saving at once cannot interleave a half-kept password; an old plaintext one is sealed now.
    if let Some(mut r) = load(c, true).await? {
        seal_legacy(c, tenant, &mut r).await?;
    }
    sqlx::query(
        "INSERT INTO email_settings (tenant_id, enabled, host, port, security, username, password, password_sealed, from_name, from_address, reply_to, user_hourly_limit, updated_by, updated_at)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, CASE WHEN $5::text IS NULL THEN NULL ELSE $6 END, $5::text IS NOT NULL AND $6::text IS NOT NULL, $7, $8, $9, $10, $11, now())
         ON CONFLICT (tenant_id) DO UPDATE SET enabled = $1, host = $2, port = $3, security = $4, username = $5,
           password = CASE WHEN $5::text IS NULL THEN NULL ELSE COALESCE($6, email_settings.password) END,
           password_sealed = CASE WHEN $5::text IS NULL THEN false WHEN $6::text IS NOT NULL THEN true ELSE email_settings.password_sealed END,
           from_name = $7, from_address = $8, reply_to = $9, user_hourly_limit = $10, updated_by = $11, updated_at = now()",
    )
    .bind(i.enabled)
    .bind(&host)
    .bind(i.port)
    .bind(&i.security)
    .bind(&username)
    .bind(&sealed)
    .bind(&from_name)
    .bind(from.to_string())
    .bind(&reply_to)
    .bind(i.user_hourly_limit)
    .bind(actor.user_id)
    .execute(&mut *c)
    .await?;
    record(
        c,
        Entry {
            actor: Some(actor.user_id),
            action: "email.settings_updated",
            entity_type: "email_settings",
            entity_id: None,
            request_id: Some(actor.request_id),
            metadata: json!({ "enabled": i.enabled, "host": host, "port": i.port, "security": i.security,
                "username": username, "password_changed": password.is_some(), "from_address": from.to_string() }),
        },
    )
    .await?;
    get_settings(c).await
}
