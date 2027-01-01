//! Native identity (ADR 0021): sign-in, refresh-token sessions, password change and reset for Atlas's own identity, the only mode.
//! Everything before the tenant is known (finding the credential, the refresh token or the reset token) uses the
//! owner pool, like `find_user`; everything after runs inside `begin_tenant`, so row-level security applies.
//! Nothing here logs or returns a password, a hash, a refresh token or a reset token, except to the one caller who must
//! hand the fresh value to its owner.
pub mod password;
mod tokens;

pub use tokens::{Signer, ACCESS_TTL_SECS, AUDIENCE};

use atlas_audit::Entry;
use atlas_database::begin_tenant;
use chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgPool};
use std::{future::Future, pin::Pin, sync::Arc};
use uuid::Uuid;

#[derive(Debug, thiserror::Error)]
pub enum NativeError {
    /// Unknown email, wrong password, no credential or disabled account: one answer for all.
    #[error("invalid email or password")]
    InvalidCredentials,
    #[error("too many attempts")]
    Locked,
    /// The password was right and the account has two-step verification on, but no code came with it.
    #[error("a verification code is required")]
    MfaRequired,
    /// The password was right but is a temporary one; the request must carry `new_password` as well.
    #[error("password change required")]
    PasswordChangeRequired,
    /// A password the policy refuses. The message is safe to show.
    #[error("{0}")]
    Policy(String),
    /// The request clashes with what exists (an address or email already taken). The message is safe to show.
    #[error("{0}")]
    Conflict(String),
    /// A refresh or reset token that is unknown, expired, used or revoked.
    #[error("invalid or expired token")]
    InvalidToken,
    /// A limit of this installation (demo mode, ADR 0042) or something it lacks right now. The message is safe to show.
    #[error("{0}")]
    Unavailable(String),
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("{0}")]
    Internal(String),
}

type Result<T> = std::result::Result<T, NativeError>;

const MAX_FAILURES_PER_ACCOUNT: i64 = 5;
const MAX_FAILURES_PER_IP: i64 = 30;
const RESET_MINUTES: i32 = 30;
/// A longer password than this is never hashed, so a huge request cannot burn CPU.
const MAX_PASSWORD_BYTES: usize = 1024;

/// Who is asking, for the session record, the rate limiter and the audit trail.
pub struct ClientCtx<'a> {
    pub ip: &'a str,
    /// Whether `ip` is a real client address, so a per-address limit means something. False when every request arrives from a
    /// proxy on the same machine or network: counting those would make one address of everybody.
    pub limit_by_ip: bool,
    pub user_agent: Option<&'a str>,
    pub request_id: Option<&'a str>,
}

pub struct LoginRequest<'a> {
    pub email: &'a str,
    pub password: &'a str,
    /// Required when the stored password is a temporary one.
    pub new_password: Option<&'a str>,
    pub remember: bool,
    /// The organisation's slug when signing in on its own address (ADR 0022): the account must belong to it, else the same
    /// generic failure as a wrong password. A narrowing only, never a grant.
    pub organisation: Option<&'a str>,
}

/// A signed-in session: the access token for the response body and the refresh token for the cookie.
pub struct Issued {
    pub access_token: String,
    pub expires_in: u64,
    pub refresh_token: String,
    /// Seconds the refresh cookie should live; `None` for a browser-session cookie.
    pub cookie_max_age: Option<i64>,
    pub session_id: Uuid,
    pub subject: String,
    pub user_id: Uuid,
    pub email: Option<String>,
    pub display_name: Option<String>,
}

#[derive(Debug, sqlx::FromRow)]
pub struct SessionInfo {
    pub id: Uuid,
    pub created_at: DateTime<Utc>,
    pub last_used_at: DateTime<Utc>,
    pub user_agent: Option<String>,
    pub ip: Option<String>,
    pub remember: bool,
}

// Tokens are hashed in SQL (built in since Postgres 11), as invitations are, so no hashing dependency is needed.
macro_rules! hash {
    ($n:literal) => {
        concat!("encode(sha256(convert_to(", $n, ", 'UTF8')), 'hex')")
    };
}

macro_rules! tenant {
    () => {
        "NULLIF(current_setting('app.tenant_id', true), '')::uuid"
    };
}

mod mfa;
pub use mfa::{
    confirm as mfa_confirm, disable as mfa_disable, enrol as mfa_enrol, status as mfa_status,
    Enrolment, MfaStatus,
};

/// 244 random bits from the OS generator (two v4 UUIDs), the same way invitation tokens are made.
/// A one-time password an administrator hands over; the person must replace it at first sign-in.
pub fn temporary_password() -> String {
    let a = Uuid::new_v4().simple().to_string();
    format!("{}-{}-{}-{}", &a[0..6], &a[6..12], &a[12..18], &a[18..24])
}

fn new_token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

fn norm(email: &str) -> String {
    email.trim().to_lowercase().chars().take(254).collect()
}

/// (absolute lifetime, idle lifetime) in seconds.
fn lifetimes(remember: bool) -> (i64, i64) {
    if remember {
        (30 * 86_400, 7 * 86_400)
    } else {
        (12 * 3_600, 12 * 3_600)
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| NativeError::Internal(e.to_string()))
}

/// Hashes a password off the async threads. Policy is checked by the caller first.
pub async fn hash_password(password: &str) -> Result<String> {
    let p = password.to_owned();
    blocking(move || password::hash(&p))
        .await?
        .map_err(NativeError::Internal)
}

async fn audit(
    c: &mut PgConnection,
    actor: Uuid,
    action: &str,
    rid: Option<&str>,
    meta: serde_json::Value,
) -> Result<()> {
    atlas_audit::record(
        c,
        Entry {
            actor: Some(actor),
            action,
            entity_type: "user",
            entity_id: Some(actor),
            request_id: rid,
            metadata: meta,
        },
    )
    .await?;
    Ok(())
}

// ---- rate limiting and lockout (login_attempts: owner path only) ----

async fn limit_check(
    pool: impl sqlx::PgExecutor<'_>,
    kind: &str,
    subject: &str,
    ip: &str,
    by_address: bool,
) -> Result<()> {
    let (by_subject, by_ip): (i64, i64) = sqlx::query_as(
        "SELECT
           (SELECT count(*) FROM login_attempts WHERE kind = $1 AND subject = $2 AND NOT succeeded
              AND at > GREATEST(now() - interval '15 minutes',
                                COALESCE((SELECT max(at) FROM login_attempts WHERE kind = $1 AND subject = $2 AND succeeded), '-infinity'))),
           (SELECT CASE WHEN $4 THEN (SELECT count(*) FROM login_attempts WHERE kind = $1 AND ip = $3 AND NOT succeeded AND at > now() - interval '15 minutes') ELSE 0 END)"
    )
    .bind(kind)
    .bind(subject)
    .bind(ip)
    .bind(by_address)
    .fetch_one(pool)
    .await?;
    if by_subject >= MAX_FAILURES_PER_ACCOUNT || by_ip >= MAX_FAILURES_PER_IP {
        return Err(NativeError::Locked);
    }
    Ok(())
}

async fn limit_record(
    pool: impl sqlx::PgExecutor<'_>,
    kind: &str,
    subject: &str,
    ip: &str,
    succeeded: bool,
) {
    let r = sqlx::query(
        "INSERT INTO login_attempts (kind, subject, ip, succeeded) VALUES ($1, $2, $3, $4)",
    )
    .bind(kind)
    .bind(subject)
    .bind(ip)
    .bind(succeeded)
    .execute(pool)
    .await;
    if let Err(e) = r {
        tracing::error!(error = %e, "could not record sign-in attempt");
    }
}

// ---- sign-in ----

#[derive(sqlx::FromRow)]
struct Cred {
    id: Uuid,
    tenant_id: Uuid,
    subject: String,
    active: bool,
    email: Option<String>,
    display_name: Option<String>,
    password_hash: String,
    must_change: bool,
}

/// Signs a person in with email and password. See the ADR for the lockout and error rules.
pub async fn login(
    pool: &PgPool,
    signer: &Signer,
    req: LoginRequest<'_>,
    ctx: &ClientCtx<'_>,
) -> Result<Issued> {
    login_with_code(pool, signer, req, None, None, ctx).await
}

/// `login` for callers that can check a second factor: `code` is a TOTP or recovery code (ADR 0047), `vault` opens the secret. An
/// account with MFA on and no code answers `MfaRequired`; a wrong, replayed or reused code answers like a wrong password.
pub async fn login_with_code(
    pool: &PgPool,
    signer: &Signer,
    req: LoginRequest<'_>,
    code: Option<&str>,
    vault: Option<&atlas_ai::Vault>,
    ctx: &ClientCtx<'_>,
) -> Result<Issued> {
    let email = norm(req.email);
    // One per-email critical section (ADR 0047): limit check, password, second factor and the failure record. Nothing is written
    // before the verdict, so a dropped request leaves no row, and at most 5 wrong guesses are ever evaluated per window.
    let mut gate = guarded(pool, &email, ctx).await?;
    // The one pre-tenant query: keyed on the email within this installation's issuer, one row at most.
    let cred: Option<Cred> = sqlx::query_as(
        "SELECT u.id, u.tenant_id, u.subject, (u.active AND (u.expires_at IS NULL OR u.expires_at > now())) AS active, u.email, u.display_name, c.password_hash, c.must_change
         FROM users u JOIN user_credentials c ON c.tenant_id = u.tenant_id AND c.user_id = u.id
         WHERE lower(u.email) = $1 AND u.issuer = $2
           AND u.tenant_id NOT IN (SELECT id FROM tenants WHERE deleted_at IS NOT NULL)
           AND ($3::text IS NULL OR u.tenant_id = (SELECT id FROM tenants WHERE slug = $3))",
    )
    .bind(&email)
    .bind(signer.issuer())
    .bind(req.organisation.map(|o| o.trim().to_lowercase()))
    .fetch_optional(&mut *gate)
    .await?;
    // An unknown email is checked against a dummy hash of the same cost, so the two paths take the same time.
    let stored = cred
        .as_ref()
        .map(|c| c.password_hash.clone())
        .unwrap_or_else(|| password::dummy_hash().to_owned());
    let given = if req.password.len() > MAX_PASSWORD_BYTES {
        String::new()
    } else {
        req.password.to_owned()
    };
    let verified = blocking(move || password::verify(&given, &stored)).await?;
    let cred = match cred {
        Some(c) if verified && c.active => c,
        _ => return Err(reject(gate, &email, ctx.ip).await?),
    };
    let mut new_hash = None;
    if cred.must_change {
        let Some(new) = req.new_password else {
            // No success row: it would reset the failure count, and an account with MFA could be probed with wrong codes in between.
            return Err(NativeError::PasswordChangeRequired);
        };
        password::check_policy(new, &email, cred.display_name.as_deref())
            .map_err(NativeError::Policy)?;
        if new == req.password {
            return Err(NativeError::Policy(
                "choose a different password from the temporary one".into(),
            ));
        }
        new_hash = Some(hash_password(new).await?);
    }
    // Before anything is written: a wrong code must not replace a temporary password or start a session.
    let second_factor = match second_factor(&mut gate, vault, &cred, code).await {
        Err(NativeError::InvalidCredentials) => return Err(reject(gate, &email, ctx.ip).await?),
        r => r?,
    };
    gate.commit().await?;
    let mut tx = begin_tenant(pool, cred.tenant_id).await?;
    if let Some(h) = &new_hash {
        store_credential(&mut tx, cred.id, h, false).await?;
        audit(
            &mut tx,
            cred.id,
            "auth.password_changed",
            ctx.request_id,
            serde_json::json!({ "via": "first_sign_in" }),
        )
        .await?;
    }
    let (session_id, refresh_token) = create_session(&mut tx, cred.id, req.remember, ctx).await?;
    audit(
        &mut tx,
        cred.id,
        "auth.login",
        ctx.request_id,
        serde_json::json!({ "session": session_id.to_string(), "remember": req.remember, "second_factor": second_factor }),
    )
    .await?;
    tx.commit().await?;
    limit_record(pool, "login", &email, ctx.ip, true).await;
    purge_old(pool).await;
    issue(
        signer,
        session_id,
        refresh_token,
        req.remember,
        cred.subject,
        cred.id,
        cred.email,
        cred.display_name,
    )
}

/// Seconds the database lock is waited for once this process's own queue for the email has been passed. Short: the connection is held meanwhile.
const LOCK_WAIT_SECS: u32 = 1;
/// How long a request queues in this process for an email's turn (no pool connection is held while queueing).
const QUEUE_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// Per-email turns inside this process. Queueing here, not on a database lock, keeps waiting requests off the connection pool.
static TURNS: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
> = std::sync::LazyLock::new(Default::default);

struct Turn {
    key: String,
    held: Option<tokio::sync::OwnedMutexGuard<()>>,
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.held.take();
        let mut m = TURNS.lock().unwrap_or_else(|e| e.into_inner());
        if m.get(&self.key).is_some_and(|a| Arc::strong_count(a) == 1) {
            m.remove(&self.key);
        }
    }
}

/// A guarded attempt (see `guarded`): one owner connection in a transaction, plus the email's turn. Dropping it rolls back
/// and writes nothing.
struct Gated {
    tx: sqlx::Transaction<'static, sqlx::Postgres>,
    _turn: Turn,
}

impl std::ops::Deref for Gated {
    type Target = PgConnection;
    fn deref(&self) -> &PgConnection {
        &self.tx
    }
}

impl std::ops::DerefMut for Gated {
    fn deref_mut(&mut self) -> &mut PgConnection {
        &mut self.tx
    }
}

impl Gated {
    async fn commit(self) -> Result<()> {
        Ok(self.tx.commit().await?)
    }
}

fn busy() -> NativeError {
    NativeError::Unavailable(
        "too many attempts at once for this account; try again in a moment".into(),
    )
}

/// Starts the critical section every guess at one account's credentials runs in (ADR 0047), keyed on the account's email
/// everywhere (sign-in, change password, confirm, disable) so they share one budget. Requests for an email queue in this process
/// first (at most `QUEUE_WAIT`, no connection held), then take one connection and a per-email advisory lock (for several API
/// processes; waiting at most `LOCK_WAIT_SECS`), with the failure limit checked under it: each guess sees the failures recorded
/// before it. The caller decides, then ends with `reject` (records the failure) or `commit`. Anything else rolls back.
async fn guarded(pool: &PgPool, subject: &str, ctx: &ClientCtx<'_>) -> Result<Gated> {
    let lock = TURNS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(subject.to_owned())
        .or_default()
        .clone();
    let held = tokio::time::timeout(QUEUE_WAIT, lock.lock_owned())
        .await
        .map_err(|_| busy())?;
    let turn = Turn {
        key: subject.to_owned(),
        held: Some(held),
    };
    let mut tx = tokio::time::timeout(std::time::Duration::from_secs(2), pool.begin())
        .await
        .map_err(|_| busy())??;
    sqlx::query("SELECT set_config('lock_timeout', $1, true)")
        .bind(format!("{}s", LOCK_WAIT_SECS))
        .execute(&mut *tx)
        .await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("mfa-lock:{subject}"))
        .execute(&mut *tx)
        .await
        .map_err(|e| match e {
            // 55P03: lock_not_available, the wait above ran out.
            sqlx::Error::Database(d) if d.code().as_deref() == Some("55P03") => busy(),
            e => e.into(),
        })?;
    limit_check(&mut *tx, "login", subject, ctx.ip, ctx.limit_by_ip).await?;
    Ok(Gated { tx, _turn: turn })
}

/// Ends a guarded attempt with a wrong guess: records the failure and commits, so the next one in the queue counts it.
async fn reject(mut g: Gated, subject: &str, ip: &str) -> Result<NativeError> {
    limit_record(&mut *g.tx, "login", subject, ip, false).await;
    g.commit().await?;
    Ok(NativeError::InvalidCredentials)
}

/// The second-factor step of sign-in (ADR 0047), inside the attempt's guard. A wrong code answers `InvalidCredentials`.
async fn second_factor(
    gate: &mut Gated,
    vault: Option<&atlas_ai::Vault>,
    cred: &Cred,
    code: Option<&str>,
) -> Result<Option<&'static str>> {
    mfa::check_login(gate, vault, cred.tenant_id, cred.id, code).await
}

/// Housekeeping on the owner path: old attempts, dead refresh tokens and old outbox mail go.
async fn purge_old(pool: &PgPool) {
    for sql in [
        "DELETE FROM login_attempts WHERE at < now() - interval '1 day'",
        "DELETE FROM refresh_tokens WHERE expires_at < now() - interval '7 days'",
        "DELETE FROM mail_outbox WHERE created_at < now() - interval '7 days'",
    ] {
        if let Err(e) = sqlx::query(sql).execute(pool).await {
            tracing::warn!(error = %e, "identity housekeeping failed");
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn issue(
    signer: &Signer,
    session_id: Uuid,
    refresh_token: String,
    remember: bool,
    subject: String,
    user_id: Uuid,
    email: Option<String>,
    display_name: Option<String>,
) -> Result<Issued> {
    let access_token = signer
        .sign(&subject, session_id)
        .map_err(NativeError::Internal)?;
    Ok(Issued {
        access_token,
        expires_in: ACCESS_TTL_SECS,
        refresh_token,
        cookie_max_age: remember.then(|| lifetimes(true).1),
        session_id,
        subject,
        user_id,
        email,
        display_name,
    })
}

/// Starts a session and its first refresh token on the caller's tenant transaction.
async fn create_session(
    c: &mut PgConnection,
    user_id: Uuid,
    remember: bool,
    ctx: &ClientCtx<'_>,
) -> Result<(Uuid, String)> {
    let (absolute, idle) = lifetimes(remember);
    let session_id: Uuid = sqlx::query_scalar(concat!(
        "INSERT INTO auth_sessions (tenant_id, user_id, remember, user_agent, ip, expires_at)
         VALUES (",
        tenant!(),
        ", $1, $2, $3, $4, now() + make_interval(secs => $5)) RETURNING id"
    ))
    .bind(user_id)
    .bind(remember)
    .bind(
        ctx.user_agent
            .map(|s| s.chars().take(200).collect::<String>()),
    )
    .bind(ctx.ip.chars().take(64).collect::<String>())
    .bind(absolute as f64)
    .fetch_one(&mut *c)
    .await?;
    let token = new_token();
    insert_refresh(c, session_id, &token, idle).await?;
    Ok((session_id, token))
}

async fn insert_refresh(
    c: &mut PgConnection,
    session_id: Uuid,
    token: &str,
    idle_secs: i64,
) -> Result<()> {
    sqlx::query(concat!(
        "INSERT INTO refresh_tokens (tenant_id, session_id, token_hash, expires_at)
         SELECT ",
        tenant!(),
        ", s.id, ",
        hash!("$2"),
        ", LEAST(now() + make_interval(secs => $3), s.expires_at)
         FROM auth_sessions s WHERE s.id = $1"
    ))
    .bind(session_id)
    .bind(token)
    .bind(idle_secs as f64)
    .execute(c)
    .await?;
    Ok(())
}

/// Writes or replaces a user's credential. `must_change` marks a temporary password.
pub async fn store_credential(
    c: &mut PgConnection,
    user_id: Uuid,
    hash: &str,
    must_change: bool,
) -> Result<()> {
    sqlx::query(concat!(
        "INSERT INTO user_credentials (tenant_id, user_id, password_hash, must_change) VALUES (", tenant!(), ", $1, $2, $3)
         ON CONFLICT (user_id) DO UPDATE SET password_hash = EXCLUDED.password_hash, must_change = EXCLUDED.must_change, updated_at = now()"
    ))
    .bind(user_id)
    .bind(hash)
    .bind(must_change)
    .execute(c)
    .await?;
    Ok(())
}

/// Makes `user_id` a native account of `issuer` (Atlas itself). A user created while the installation used another
/// identity provider keeps their row, roles and history but carries that provider's issuer and subject, so they cannot
/// sign in; whoever sets their first native credential (a reset link or an administrator) calls this in the same
/// transaction. Matching is by the user row the link or administrator named, i.e. by the email they were invited with.
pub async fn adopt(c: &mut PgConnection, user_id: Uuid, issuer: &str) -> Result<()> {
    sqlx::query(
        "UPDATE users SET issuer = $2, subject = gen_random_uuid()::text WHERE id = $1 AND issuer <> $2",
    )
    .bind(user_id)
    .bind(issuer)
    .execute(c)
    .await?;
    Ok(())
}

/// Ends the user's sessions (all, or all but `except`). Returns how many were ended.
pub async fn revoke_sessions(
    c: &mut PgConnection,
    user_id: Uuid,
    except: Option<Uuid>,
    reason: &str,
) -> Result<u64> {
    Ok(sqlx::query(
        "UPDATE auth_sessions SET revoked_at = now(), revoked_reason = $3
         WHERE user_id = $1 AND revoked_at IS NULL AND ($2::uuid IS NULL OR id <> $2)",
    )
    .bind(user_id)
    .bind(except)
    .bind(reason)
    .execute(c)
    .await?
    .rows_affected())
}

// ---- refresh ----

#[derive(sqlx::FromRow)]
struct RefreshRow {
    token_id: Uuid,
    tenant_id: Uuid,
    session_id: Uuid,
    user_id: Uuid,
    remember: bool,
    used: bool,
    dead: bool,
    active: bool,
    revoked: bool,
    subject: String,
    email: Option<String>,
    display_name: Option<String>,
}

async fn find_refresh(pool: &PgPool, raw: &str) -> Result<Option<RefreshRow>> {
    if raw.is_empty() || raw.len() > 200 {
        return Ok(None);
    }
    Ok(sqlx::query_as(concat!(
        "SELECT t.id AS token_id, t.tenant_id, t.session_id, s.user_id, s.remember, t.used_at IS NOT NULL AS used,
                (t.expires_at <= now() OR s.expires_at <= now()) AS dead, (u.active AND (u.expires_at IS NULL OR u.expires_at > now()) AND NOT EXISTS (SELECT 1 FROM tenants d WHERE d.id = u.tenant_id AND d.deleted_at IS NOT NULL)) AS active, s.revoked_at IS NOT NULL AS revoked,
                u.subject, u.email, u.display_name
         FROM refresh_tokens t
         JOIN auth_sessions s ON s.tenant_id = t.tenant_id AND s.id = t.session_id
         JOIN users u ON u.tenant_id = s.tenant_id AND u.id = s.user_id
         WHERE t.token_hash = ", hash!("$1")
    ))
    .bind(raw)
    .fetch_optional(pool)
    .await?)
}

/// A rotated token came back: someone has a copy. End the whole session.
async fn revoke_for_reuse(pool: &PgPool, row: &RefreshRow, rid: Option<&str>) -> Result<()> {
    let mut tx = begin_tenant(pool, row.tenant_id).await?;
    let n = sqlx::query("UPDATE auth_sessions SET revoked_at = now(), revoked_reason = 'reuse_detected' WHERE id = $1 AND revoked_at IS NULL")
        .bind(row.session_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if n > 0 {
        tracing::warn!(user = %row.user_id, session = %row.session_id, "refresh token reuse: session revoked");
        audit(
            &mut tx,
            row.user_id,
            "auth.session_reuse_detected",
            rid,
            serde_json::json!({ "session": row.session_id.to_string() }),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Trades a refresh token for a new access token and a new refresh token (the old one stops working).
pub async fn refresh(
    pool: &PgPool,
    signer: &Signer,
    raw: &str,
    ctx: &ClientCtx<'_>,
) -> Result<Issued> {
    let Some(row) = find_refresh(pool, raw).await? else {
        return Err(NativeError::InvalidToken);
    };
    if row.used {
        if !row.revoked {
            revoke_for_reuse(pool, &row, ctx.request_id).await?;
        }
        return Err(NativeError::InvalidToken);
    }
    if row.revoked || row.dead || !row.active {
        return Err(NativeError::InvalidToken);
    }
    let (_, idle) = lifetimes(row.remember);
    let mut tx = begin_tenant(pool, row.tenant_id).await?;
    let claimed =
        sqlx::query("UPDATE refresh_tokens SET used_at = now() WHERE id = $1 AND used_at IS NULL")
            .bind(row.token_id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
    if claimed != 1 {
        // Two requests raced on one token: the loser looks exactly like a replay.
        tx.rollback().await?;
        revoke_for_reuse(pool, &row, ctx.request_id).await?;
        return Err(NativeError::InvalidToken);
    }
    let token = new_token();
    insert_refresh(&mut tx, row.session_id, &token, idle).await?;
    sqlx::query("UPDATE auth_sessions SET last_used_at = now() WHERE id = $1")
        .bind(row.session_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    issue(
        signer,
        row.session_id,
        token,
        row.remember,
        row.subject,
        row.user_id,
        row.email,
        row.display_name,
    )
}

/// Ends the session this refresh token belongs to. Unknown tokens are ignored (signing out twice is fine).
pub async fn logout(pool: &PgPool, raw: &str, ctx: &ClientCtx<'_>) -> Result<()> {
    let Some(row) = find_refresh(pool, raw).await? else {
        return Ok(());
    };
    let mut tx = begin_tenant(pool, row.tenant_id).await?;
    let n = sqlx::query("UPDATE auth_sessions SET revoked_at = now(), revoked_reason = 'logout' WHERE id = $1 AND revoked_at IS NULL")
        .bind(row.session_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if n > 0 {
        audit(
            &mut tx,
            row.user_id,
            "auth.logout",
            ctx.request_id,
            serde_json::json!({ "session": row.session_id.to_string() }),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// The session a refresh cookie belongs to, if it is a live one of this user (to keep it when ending the others).
pub async fn session_of(pool: &PgPool, raw: &str, user_id: Uuid) -> Result<Option<Uuid>> {
    Ok(find_refresh(pool, raw)
        .await?
        .filter(|r| r.user_id == user_id && !r.revoked)
        .map(|r| r.session_id))
}

/// "Sign out everywhere": ends every session of the user.
pub async fn logout_all(
    pool: &PgPool,
    tenant_id: Uuid,
    user_id: Uuid,
    ctx: &ClientCtx<'_>,
) -> Result<u64> {
    let mut tx = begin_tenant(pool, tenant_id).await?;
    let n = revoke_sessions(&mut tx, user_id, None, "logout_all").await?;
    audit(
        &mut tx,
        user_id,
        "auth.logout_all",
        ctx.request_id,
        serde_json::json!({ "sessions": n }),
    )
    .await?;
    tx.commit().await?;
    Ok(n)
}

/// The user's live sessions, newest first. `current` is flagged by the caller.
pub async fn sessions(pool: &PgPool, tenant_id: Uuid, user_id: Uuid) -> Result<Vec<SessionInfo>> {
    let mut tx = begin_tenant(pool, tenant_id).await?;
    let rows = sqlx::query_as(
        "SELECT id, created_at, last_used_at, user_agent, ip, remember FROM auth_sessions
         WHERE user_id = $1 AND revoked_at IS NULL AND expires_at > now() ORDER BY last_used_at DESC",
    )
    .bind(user_id)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(rows)
}

// ---- change password ----

/// Changes the signed-in user's password after checking the current one, and ends their other sessions.
pub async fn change_password(
    pool: &PgPool,
    tenant_id: Uuid,
    user_id: Uuid,
    current: &str,
    new: &str,
    keep_session: Option<Uuid>,
    ctx: &ClientCtx<'_>,
) -> Result<()> {
    // Same guard and budget as sign-in, and one connection for the whole call (a second one, asked for while holding the first,
    // deadlocks the pool under load). The email only names the budget; the row is read again under the guard.
    let key: Option<String> = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(pool)
        .await?
        .flatten();
    let key = norm(&key.unwrap_or_default());
    let mut tx = guarded(pool, &key, ctx).await?;
    mfa::as_tenant(&mut tx, tenant_id).await?;
    let row: Option<(String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT c.password_hash, u.email, u.display_name FROM user_credentials c JOIN users u ON u.tenant_id = c.tenant_id AND u.id = c.user_id
         WHERE c.user_id = $1",
    )
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((stored, email, name)) = row else {
        return Err(NativeError::InvalidCredentials);
    };
    let email = email.unwrap_or_default();
    let given = if current.len() > MAX_PASSWORD_BYTES {
        String::new()
    } else {
        current.to_owned()
    };
    if !blocking(move || password::verify(&given, &stored)).await? {
        sqlx::query("RESET ROLE").execute(&mut *tx).await?;
        return Err(reject(tx, &key, ctx.ip).await?);
    }
    password::check_policy(new, &email, name.as_deref()).map_err(NativeError::Policy)?;
    if new == current {
        return Err(NativeError::Policy(
            "choose a different password from the current one".into(),
        ));
    }
    let hash = hash_password(new).await?;
    store_credential(&mut tx, user_id, &hash, false).await?;
    let n = revoke_sessions(&mut tx, user_id, keep_session, "password_changed").await?;
    audit(
        &mut tx,
        user_id,
        "auth.password_changed",
        ctx.request_id,
        serde_json::json!({ "via": "change", "sessions_ended": n }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

// ---- reset links ----

/// Mail delivery. The only implementation today writes to the outbox table; an SMTP sender would be another one.
pub trait Mailer: Send + Sync {
    fn send<'a>(
        &'a self,
        c: &'a mut PgConnection,
        to: &'a str,
        subject: &'a str,
        body: &'a str,
    ) -> Pin<Box<dyn Future<Output = std::result::Result<(), sqlx::Error>> + Send + 'a>>;
}

/// Writes the message to `mail_outbox` in the caller's tenant transaction. The body is never logged.
pub struct OutboxMailer;

impl Mailer for OutboxMailer {
    fn send<'a>(
        &'a self,
        c: &'a mut PgConnection,
        to: &'a str,
        subject: &'a str,
        body: &'a str,
    ) -> Pin<Box<dyn Future<Output = std::result::Result<(), sqlx::Error>> + Send + 'a>> {
        Box::pin(async move {
            sqlx::query(concat!(
                "INSERT INTO mail_outbox (tenant_id, to_email, subject, body) VALUES (",
                tenant!(),
                ", $1, $2, $3)"
            ))
            .bind(to)
            .bind(subject)
            .bind(body)
            .execute(c)
            .await?;
            Ok(())
        })
    }
}

/// Makes a one-time reset link token for the user (replacing any earlier unused one). Valid 30 minutes, once.
/// Returns the raw token, shown to its recipient only; just its hash is stored.
pub async fn issue_reset(
    c: &mut PgConnection,
    user_id: Uuid,
    created_by: Option<Uuid>,
) -> Result<(String, DateTime<Utc>)> {
    sqlx::query(
        "UPDATE password_resets SET used_at = now() WHERE user_id = $1 AND used_at IS NULL",
    )
    .bind(user_id)
    .execute(&mut *c)
    .await?;
    let token = new_token();
    let expires: DateTime<Utc> = sqlx::query_scalar(concat!(
        "INSERT INTO password_resets (tenant_id, user_id, token_hash, created_by, expires_at)
         VALUES (",
        tenant!(),
        ", $1, ",
        hash!("$2"),
        ", $3, now() + make_interval(mins => $4)) RETURNING expires_at"
    ))
    .bind(user_id)
    .bind(&token)
    .bind(created_by)
    .bind(RESET_MINUTES)
    .fetch_one(c)
    .await?;
    Ok((token, expires))
}

/// "Forgot password". Always succeeds from the caller's side whether or not the email exists, and the real work is
/// done off the response path, so neither the answer nor its timing says which. Rate limited per email and per IP.
pub async fn forgot(
    pool: &PgPool,
    mailer: Arc<dyn Mailer>,
    issuer: &str,
    public_url: &str,
    email: &str,
    ctx: &ClientCtx<'_>,
) -> Result<()> {
    let email = norm(email);
    limit_check(pool, "forgot", &email, ctx.ip, ctx.limit_by_ip).await?;
    limit_record(pool, "forgot", &email, ctx.ip, false).await;
    let (pool, issuer, url, rid) = (
        pool.clone(),
        issuer.to_owned(),
        public_url.trim_end_matches('/').to_owned(),
        ctx.request_id.map(str::to_owned),
    );
    tokio::spawn(async move {
        if let Err(e) = forgot_now(
            &pool,
            mailer.as_ref(),
            &issuer,
            &url,
            &email,
            rid.as_deref(),
        )
        .await
        {
            tracing::error!(error = %e, "forgot-password work failed");
        }
    });
    Ok(())
}

/// The work behind [`forgot`]: find the account and queue the link. Public for tests.
pub async fn forgot_now(
    pool: &PgPool,
    mailer: &dyn Mailer,
    issuer: &str,
    public_url: &str,
    email: &str,
    rid: Option<&str>,
) -> Result<()> {
    let found: Option<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT u.tenant_id, u.id FROM users u JOIN user_credentials c ON c.tenant_id = u.tenant_id AND c.user_id = u.id
         WHERE lower(u.email) = $1 AND u.issuer = $2 AND u.active
           AND u.tenant_id NOT IN (SELECT id FROM tenants WHERE deleted_at IS NOT NULL)",
    )
    .bind(email)
    .bind(issuer)
    .fetch_optional(pool)
    .await?;
    let Some((tenant_id, user_id)) = found else {
        return Ok(());
    };
    let mut tx = begin_tenant(pool, tenant_id).await?;
    let (token, _) = issue_reset(&mut tx, user_id, None).await?;
    let body = format!("Someone asked to reset your Atlas password. If it was you, open this link within {RESET_MINUTES} minutes:\n\n{public_url}/reset-password?token={token}\n\nIf it was not you, ignore this message.");
    mailer
        .send(&mut tx, email, "Reset your Atlas password", &body)
        .await?;
    audit(
        &mut tx,
        user_id,
        "auth.reset_requested",
        rid,
        serde_json::json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

/// (reset id, tenant, user, email, display name)
type ResetRow = (Uuid, Uuid, Uuid, Option<String>, Option<String>);

/// Sets a new password with a reset token: single use, 30 minutes, ends every session of the user.
pub async fn reset_with_token(
    pool: &PgPool,
    issuer: &str,
    token: &str,
    new: &str,
    ctx: &ClientCtx<'_>,
) -> Result<()> {
    if token.is_empty() || token.len() > 200 {
        return Err(NativeError::InvalidToken);
    }
    // Pre-tenant, keyed on the unique token hash.
    let found: Option<ResetRow> = sqlx::query_as(concat!(
        "SELECT r.id, r.tenant_id, r.user_id, u.email, u.display_name FROM password_resets r
         JOIN users u ON u.tenant_id = r.tenant_id AND u.id = r.user_id
         WHERE r.token_hash = ",
        hash!("$1"),
        " AND r.used_at IS NULL AND r.expires_at > now() AND u.active AND r.tenant_id NOT IN (SELECT id FROM tenants WHERE deleted_at IS NOT NULL)"
    ))
    .bind(token)
    .fetch_optional(pool)
    .await?;
    let Some((reset_id, tenant_id, user_id, email, name)) = found else {
        return Err(NativeError::InvalidToken);
    };
    // A refused password leaves the link usable, so the person can try again.
    password::check_policy(new, email.as_deref().unwrap_or(""), name.as_deref())
        .map_err(NativeError::Policy)?;
    let hash = hash_password(new).await?;
    let mut tx = begin_tenant(pool, tenant_id).await?;
    let used = sqlx::query("UPDATE password_resets SET used_at = now() WHERE id = $1 AND used_at IS NULL AND expires_at > now()")
        .bind(reset_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if used != 1 {
        return Err(NativeError::InvalidToken);
    }
    adopt(&mut tx, user_id, issuer).await?;
    store_credential(&mut tx, user_id, &hash, false).await?;
    let n = revoke_sessions(&mut tx, user_id, None, "password_reset").await?;
    audit(
        &mut tx,
        user_id,
        "auth.password_reset",
        ctx.request_id,
        serde_json::json!({ "sessions_ended": n }),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

mod demo;
mod signup;
pub use demo::*;
pub use signup::*;

#[cfg(test)]
mod demo_tests;
#[cfg(test)]
mod mfa_tests;
#[cfg(test)]
mod signup_tests;
#[cfg(test)]
mod tests;
