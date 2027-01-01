//! Invitations: an administrator invites an email address with a role; the invitee opens a link and gets an account.
//! The link carries a random token. Only its SHA-256 is stored, so a database leak yields no working link, and the
//! token is shown once (at create and at resend).
use atlas_administration::UserRow;
use atlas_audit::{record, Actor, Entry};
use atlas_errors::ApiError;
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{PgConnection, PgPool};
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Invitation {
    pub id: Uuid,
    pub email: String,
    pub role_id: Uuid,
    pub role_name: String,
    /// `pending`, `expired`, `accepted` or `revoked`.
    pub status: String,
    pub expires_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
}

/// An invitation and its one-time token. The token is not recoverable later: resend makes a new one.
#[derive(Debug, Serialize, ToSchema)]
pub struct Issued {
    pub invitation: Invitation,
    pub token: String,
}

/// An open invitation found by its token, before any tenant is known.
#[derive(Debug, sqlx::FromRow)]
pub struct Open {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub email: String,
    pub role_id: Uuid,
    pub organisation: String,
}

// Hash in SQL (built in since Postgres 11) so no hashing dependency is needed.
macro_rules! hash {
    ($n:literal) => {
        concat!("encode(sha256(convert_to(", $n, ", 'UTF8')), 'hex')")
    };
}

macro_rules! select {
    () => {
        "SELECT i.id, i.email, i.role_id, r.name AS role_name, i.expires_at, i.created_at,
           CASE WHEN i.accepted_at IS NOT NULL THEN 'accepted' WHEN i.revoked_at IS NOT NULL THEN 'revoked'
                WHEN i.expires_at <= now() THEN 'expired' ELSE 'pending' END AS status
         FROM invitations i JOIN roles r ON r.tenant_id = i.tenant_id AND r.id = i.role_id"
    };
}

fn new_token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

fn bad(m: &str) -> ApiError {
    ApiError::Validation(m.into())
}

async fn get(c: &mut PgConnection, id: Uuid) -> Result<Invitation, ApiError> {
    sqlx::query_as(concat!(select!(), " WHERE i.id = $1"))
        .bind(id)
        .fetch_optional(c)
        .await?
        .ok_or(ApiError::NotFound("invitation"))
}

pub async fn list(c: &mut PgConnection) -> Result<Vec<Invitation>, ApiError> {
    Ok(
        sqlx::query_as(concat!(select!(), " ORDER BY i.created_at DESC"))
            .fetch_all(c)
            .await?,
    )
}

async fn audit(
    c: &mut PgConnection,
    actor: Uuid,
    rid: &str,
    action: &str,
    id: Uuid,
    email: &str,
) -> Result<(), ApiError> {
    record(
        c,
        Entry {
            actor: Some(actor),
            action,
            entity_type: "invitation",
            entity_id: Some(id),
            request_id: Some(rid),
            metadata: serde_json::json!({ "email": email }),
        },
    )
    .await?;
    Ok(())
}

/// Invites an email address to join with `role_id`. The role must be one the inviter may hand out, the email must
/// not belong to a user already, and only one invitation per email can be open (409; resend or revoke it).
pub async fn create(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    email: &str,
    role_id: Uuid,
) -> Result<Issued, ApiError> {
    let email = email.trim().to_lowercase();
    if email.len() > 254
        || !email.contains('@')
        || email.starts_with('@')
        || email.ends_with('@')
        || email.contains(' ')
    {
        return Err(bad("enter a valid email address"));
    }
    atlas_administration::lock_tenant(&mut *c).await?;
    atlas_administration::check_assignable(&mut *c, actor.user_id, &[role_id]).await?;
    if email_taken(&mut *c, &email).await? {
        return Err(ApiError::Conflict(
            "a user with this email already exists".into(),
        ));
    }
    let token = new_token();
    let id: Uuid = sqlx::query_scalar(concat!(
        "INSERT INTO invitations (tenant_id, email, role_id, token_hash, expires_at, created_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, ",
        hash!("$3"),
        ", now() + interval '7 days', $4) RETURNING id"
    ))
    .bind(&email)
    .bind(role_id)
    .bind(&token)
    .bind(actor.user_id)
    .fetch_one(&mut *c)
    .await
    .map_err(
        |e| match e.as_database_error().and_then(|d| d.code()).as_deref() {
            Some("23505") => ApiError::Conflict(
                "this email already has an open invitation; resend or revoke it".into(),
            ),
            _ => e.into(),
        },
    )?;
    audit(
        c,
        actor.user_id,
        actor.request_id,
        "invitation.created",
        id,
        &email,
    )
    .await?;
    Ok(Issued {
        invitation: get(c, id).await?,
        token,
    })
}

async fn email_taken(c: &mut PgConnection, email: &str) -> Result<bool, ApiError> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE lower(email) = $1)")
            .bind(email)
            .fetch_one(c)
            .await?,
    )
}

/// Locks an invitation that can still be acted on (pending or expired) and returns its email.
async fn lock_open(c: &mut PgConnection, id: Uuid) -> Result<String, ApiError> {
    let row: Option<(String, bool)> =
        sqlx::query_as("SELECT email, accepted_at IS NOT NULL OR revoked_at IS NOT NULL FROM invitations WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *c)
            .await?;
    match row {
        None => Err(ApiError::NotFound("invitation")),
        Some((_, true)) => Err(ApiError::Conflict(
            "this invitation was already accepted or revoked".into(),
        )),
        Some((email, false)) => Ok(email),
    }
}

/// Replaces the token and extends the expiry by 7 days from now. The old link stops working at once.
pub async fn resend(c: &mut PgConnection, actor: &Actor<'_>, id: Uuid) -> Result<Issued, ApiError> {
    let email = lock_open(&mut *c, id).await?;
    let token = new_token();
    sqlx::query(concat!(
        "UPDATE invitations SET token_hash = ",
        hash!("$2"),
        ", expires_at = now() + interval '7 days' WHERE id = $1"
    ))
    .bind(id)
    .bind(&token)
    .execute(&mut *c)
    .await?;
    audit(
        c,
        actor.user_id,
        actor.request_id,
        "invitation.resent",
        id,
        &email,
    )
    .await?;
    Ok(Issued {
        invitation: get(c, id).await?,
        token,
    })
}

/// Cancels an invitation that has not been accepted; its link stops working.
pub async fn revoke(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
) -> Result<Invitation, ApiError> {
    let email = lock_open(&mut *c, id).await?;
    sqlx::query("UPDATE invitations SET revoked_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *c)
        .await?;
    audit(
        c,
        actor.user_id,
        actor.request_id,
        "invitation.revoked",
        id,
        &email,
    )
    .await?;
    get(c, id).await
}

/// Finds a pending, unexpired invitation by its token. The tenant is not known yet, so this uses the owner pool, like
/// `atlas_identity::find_user`; it is keyed on the unique token hash and returns nothing but that one invitation.
pub async fn find_open(pool: &PgPool, token: &str) -> Result<Option<Open>, ApiError> {
    Ok(sqlx::query_as(concat!(
        "SELECT i.id, i.tenant_id, i.email, i.role_id, t.name AS organisation FROM invitations i JOIN tenants t ON t.id = i.tenant_id
         WHERE t.deleted_at IS NULL AND i.token_hash = ", hash!("$1"), " AND i.accepted_at IS NULL AND i.revoked_at IS NULL AND i.expires_at > now()"
    ))
    .bind(token)
    .fetch_optional(pool)
    .await?)
}

/// Turns an open invitation into a user whose provider account (`issuer`, `subject`) already exists. Runs in the
/// invitation's tenant transaction and re-checks that it is still open, so two clicks cannot both succeed.
/// The new user is the actor of the audit entry.
pub async fn accept(
    c: &mut PgConnection,
    open: &Open,
    request_id: &str,
    issuer: &str,
    subject: &str,
    display_name: &str,
) -> Result<UserRow, ApiError> {
    let display_name = display_name.trim();
    if display_name.is_empty() || display_name.chars().count() > 100 {
        return Err(bad("name must be 1 to 100 characters"));
    }
    atlas_administration::lock_tenant(&mut *c).await?;
    let still_open: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM invitations WHERE id = $1 AND accepted_at IS NULL AND revoked_at IS NULL AND expires_at > now())",
    )
    .bind(open.id)
    .fetch_one(&mut *c)
    .await?;
    if !still_open {
        return Err(ApiError::Conflict(
            "this invitation is no longer open".into(),
        ));
    }
    if email_taken(&mut *c, &open.email).await? {
        return Err(ApiError::Conflict(
            "a user with this email already exists".into(),
        ));
    }
    let user_id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject, email, display_name)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4) RETURNING id",
    )
    .bind(issuer)
    .bind(subject)
    .bind(&open.email)
    .bind(display_name)
    .fetch_one(&mut *c)
    .await?;
    sqlx::query("INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2)")
        .bind(user_id)
        .bind(open.role_id)
        .execute(&mut *c)
        .await?;
    sqlx::query("UPDATE invitations SET accepted_at = now(), user_id = $2 WHERE id = $1")
        .bind(open.id)
        .bind(user_id)
        .execute(&mut *c)
        .await?;
    audit(
        c,
        user_id,
        request_id,
        "invitation.accepted",
        open.id,
        &open.email,
    )
    .await?;
    atlas_administration::get_user(c, user_id).await
}
