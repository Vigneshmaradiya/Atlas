//! Demo mode (ADR 0042): "Try with demo data" (a throw-away user in the one shared demo organisation), the nightly rebuild of that
//! organisation, and the sweep that drops expired sign-up organisations whole. All of it runs on the owner pool, because it
//! works across tenants; the sign-in it issues is the ordinary one.
use super::*;

/// Visitors per client address per hour.
const TRIES_PER_IP_PER_HOUR: i64 = 10;
/// The least-privileged standard role that lets a visitor try the product: it creates and confirms quotations and sales orders,
/// delivers and invoices (as drafts) and reads everything except people, roles and the audit trail. It cannot add or change
/// users, roles or settings (`user.write`, `role.write`, `organisation.manage` are the administrator's), and cannot post
/// journals or payments.
pub const VISITOR_ROLE: &str = "sales_clerk";

/// The shared demo organisation's address: `ATLAS_DEMO_ORG_SLUG` (default `atlas-demo`). The API and the worker both read it here,
/// so they cannot disagree about which organisation is the shared one (the sweep must never treat it as the operator's own).
pub fn shared_slug_from_env() -> String {
    std::env::var("ATLAS_DEMO_ORG_SLUG")
        .ok()
        .map(|v| v.trim().to_lowercase())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "atlas-demo".into())
}

pub struct TryDemo<'a> {
    /// The shared organisation's address (`ATLAS_DEMO_ORG_SLUG`).
    pub org_slug: &'a str,
    /// The visitor's account stops working this many days from now.
    pub days: i64,
    /// Visitor accounts that have not expired yet, across the installation.
    pub max_users: i64,
    /// Visitor starts in the last hour across all addresses: the throttle that still works when no client address is usable
    /// (behind a tunnel without `ATLAS_TRUST_PROXY`).
    pub max_per_hour: i64,
}

/// Starts a session for a new throw-away user in the shared demo organisation. No password exists, so the account cannot be
/// signed in to again; it is its session. 429 past the per-address limit; `Unavailable` (503) when the organisation is not set
/// up or the cap is reached.
pub async fn try_demo(
    pool: &PgPool,
    signer: &Signer,
    cfg: TryDemo<'_>,
    ctx: &ClientCtx<'_>,
) -> Result<Issued> {
    let not_ready = || {
        NativeError::Unavailable(
            "The demo organisation has not been set up on this server yet. Whoever runs it needs to run scripts/demo-reset.sh (docs/deploy/organisations.md).".into(),
        )
    };
    let mut tx = pool.begin().await?;
    // One start at a time, from the first check to the commit: the throttles below count the attempts recorded in this same
    // transaction, so a burst of simultaneous starts cannot all see room.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('atlas.demo.users'))")
        .execute(&mut *tx)
        .await?;
    if ctx.limit_by_ip {
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM login_attempts WHERE kind = 'demo' AND ip = $1 AND at > now() - interval '1 hour'")
            .bind(ctx.ip)
            .fetch_one(&mut *tx)
            .await?;
        if n >= TRIES_PER_IP_PER_HOUR {
            return Err(NativeError::Locked);
        }
    }
    let hour: i64 = sqlx::query_scalar("SELECT count(*) FROM login_attempts WHERE kind = 'demo' AND at > now() - interval '1 hour'")
        .fetch_one(&mut *tx)
        .await?;
    if hour >= cfg.max_per_hour {
        return Err(NativeError::Unavailable(
            "Too many people are trying the demo right now. Try again in a few minutes.".into(),
        ));
    }
    sqlx::query(
        "INSERT INTO login_attempts (kind, subject, ip, succeeded) VALUES ('demo', $1, $1, true)",
    )
    .bind(ctx.ip)
    .execute(&mut *tx)
    .await?;
    let tenant: Uuid = sqlx::query_scalar(
        "SELECT t.id FROM tenants t WHERE t.slug = $1 AND EXISTS (SELECT 1 FROM companies c WHERE c.tenant_id = t.id)",
    )
    .bind(cfg.org_slug)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(not_ready)?;
    let live: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE expires_at > now()")
        .fetch_one(&mut *tx)
        .await?;
    if live >= cfg.max_users {
        return Err(NativeError::Unavailable(
            "The demo has too many visitors right now. Try again in a little while.".into(),
        ));
    }
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant.to_string())
        .execute(&mut *tx)
        .await?;
    // 12 hex characters of a random id make a clash all but impossible; if one happens anyway, once more with a new id (a
    // savepoint, so the failed insert does not abort the whole start).
    let (user, subject, email, name) = {
        let mut made = None;
        for attempt in 0..2 {
            let subject = Uuid::new_v4().to_string();
            let tag: String = subject.chars().filter(|c| *c != '-').take(12).collect();
            let email = format!("visitor-{tag}@demo.invalid");
            let name = format!("Visitor {}", &tag[..6]);
            let mut sp = sqlx::Acquire::begin(&mut *tx).await?;
            let r: std::result::Result<Uuid, sqlx::Error> = sqlx::query_scalar(
                "INSERT INTO users (tenant_id, issuer, subject, email, display_name, expires_at)
                 VALUES ($1, $2, $3, $4, $5, now() + make_interval(days => $6)) RETURNING id",
            )
            .bind(tenant)
            .bind(signer.issuer())
            .bind(&subject)
            .bind(&email)
            .bind(&name)
            .bind(cfg.days as i32)
            .fetch_one(&mut *sp)
            .await;
            match r {
                Ok(id) => {
                    sp.commit().await?;
                    made = Some((id, subject, email, name));
                    break;
                }
                Err(sqlx::Error::Database(e)) if e.is_unique_violation() && attempt == 0 => {
                    sp.rollback().await?;
                }
                Err(e) => return Err(e.into()),
            }
        }
        made.ok_or_else(|| NativeError::Internal("could not make a visitor address".into()))?
    };
    let granted = sqlx::query(
        "INSERT INTO user_roles (tenant_id, user_id, role_id)
         SELECT $1, $2, id FROM roles WHERE tenant_id = $1 AND name = $3 AND standard",
    )
    .bind(tenant)
    .bind(user)
    .bind(VISITOR_ROLE)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if granted != 1 {
        return Err(not_ready());
    }
    audit(
        &mut tx,
        user,
        "demo.visitor_started",
        ctx.request_id,
        serde_json::json!({ "role": VISITOR_ROLE, "days": cfg.days }),
    )
    .await?;
    let (session_id, refresh_token) = create_session(&mut tx, user, false, ctx).await?;
    audit(
        &mut tx,
        user,
        "auth.login",
        ctx.request_id,
        serde_json::json!({ "session": session_id.to_string(), "via": "demo" }),
    )
    .await?;
    tx.commit().await?;
    issue(
        signer,
        session_id,
        refresh_token,
        false,
        subject,
        user,
        Some(email),
        Some(name),
    )
}

/// Deletes every row of the organisation and then the organisation, in one transaction. Ledgers and the audit trail are
/// append-only for everyone, so this is the one deliberate exception: the whole tenant goes or nothing does. Triggers (the
/// append-only guards and the foreign-key checks) are switched off for this transaction only with `session_replication_role`,
/// which needs a superuser connection (the self-host kit's database user is one). Only rows OWNED by the organisation go: every
/// table with a column named `tenant_id`, found in the catalogue so a table added later is included. Rows of other organisations
/// that merely point at it are kept (the partner network, below). Returns false when the organisation is already gone, so
/// repeating it is harmless.
///
/// The partner network is the one place organisations share rows. A survivor keeps everything it has: its messages stay (the
/// message tables' foreign keys to `tenants` were dropped in migration 0072 for this), and its link to the dropped organisation
/// is marked `revoked` with the pointer removed. A message whose two organisations are both gone is deleted.
pub async fn drop_tenant(pool: &PgPool, tenant: Uuid) -> Result<bool> {
    let mut tx = pool.begin().await?;
    let gone = drop_in(&mut tx, tenant).await?;
    tx.commit().await?;
    Ok(gone)
}

async fn drop_in(c: &mut PgConnection, tenant: Uuid) -> Result<bool> {
    // The row lock makes a concurrent sign-in, visitor start or insert for this organisation wait, then fail once it is gone.
    let found: Option<Uuid> = sqlx::query_scalar("SELECT id FROM tenants WHERE id = $1 FOR UPDATE")
        .bind(tenant)
        .fetch_optional(&mut *c)
        .await?;
    if found.is_none() {
        return Ok(false);
    }
    sqlx::query("UPDATE auth_sessions SET revoked_at = now(), revoked_reason = 'deactivated' WHERE tenant_id = $1 AND revoked_at IS NULL")
        .bind(tenant)
        .execute(&mut *c)
        .await?;
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *c)
        .await
        .map_err(|e| {
            NativeError::Internal(format!(
                "cannot drop an organisation: the database user must be a superuser to switch off the ledger guards ({e})"
            ))
        })?;
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT c.relname::text
           FROM pg_class c
           JOIN pg_namespace n ON n.oid = c.relnamespace AND n.nspname = 'public'
           JOIN pg_attribute a ON a.attrelid = c.oid AND NOT a.attisdropped AND a.attnum > 0 AND a.attname = 'tenant_id'
          WHERE c.relkind IN ('r', 'p') AND c.relname <> 'tenants'
          ORDER BY 1",
    )
    .fetch_all(&mut *c)
    .await?;
    for table in tables {
        // Names come from the catalogue, quoted; the id is bound.
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM public.\"{table}\" WHERE tenant_id = $1"
        )))
        .bind(tenant)
        .execute(&mut *c)
        .await?;
    }
    sqlx::query("UPDATE partner_links SET status = 'revoked', counterparty_tenant_id = NULL WHERE counterparty_tenant_id = $1")
        .bind(tenant)
        .execute(&mut *c)
        .await?;
    sqlx::query("DELETE FROM tenants WHERE id = $1")
        .bind(tenant)
        .execute(&mut *c)
        .await?;
    sqlx::query(
        "DELETE FROM partner_messages m WHERE NOT EXISTS (SELECT 1 FROM tenants WHERE id = m.sender_tenant_id)
           AND NOT EXISTS (SELECT 1 FROM tenants WHERE id = m.recipient_tenant_id)",
    )
    .execute(&mut *c)
    .await?;
    sqlx::query("SET LOCAL session_replication_role = origin")
        .execute(&mut *c)
        .await?;
    Ok(true)
}

/// What one sweep did.
#[derive(Debug, Default)]
pub struct Swept {
    /// `(id, slug)` of the organisations dropped.
    pub dropped: Vec<(Uuid, String)>,
    /// Organisations that could not be dropped (`(id, slug, why)`); they are tried again at the next sweep.
    pub failed: Vec<(Uuid, String, String)>,
}

/// Whether an organisation exists that never expires and is not the shared demo organisation: the operator's own. Demo mode gives
/// nobody that by sign-up (ADR 0042); the operator makes theirs permanent with `atlas-api demo keep`, or creates it before demo mode.
pub async fn has_permanent_organisation(pool: &PgPool, shared_slug: &str) -> Result<bool> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM tenants WHERE expires_at IS NULL AND slug IS DISTINCT FROM $1)",
    )
    .bind(shared_slug)
    .fetch_one(pool)
    .await?)
}

/// Drops every organisation past its `expires_at`, one transaction each; one that fails is logged and left for the next sweep.
/// The log line is the audit record: the organisation's own audit trail goes with it. Refuses to run (loudly) while no permanent
/// organisation exists, so an operator who forgot `demo keep` loses nothing silently.
pub async fn sweep_expired(pool: &PgPool, shared_slug: &str) -> Result<Swept> {
    let due: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, slug FROM tenants WHERE expires_at IS NOT NULL AND expires_at <= now() ORDER BY expires_at LIMIT 50",
    )
    .fetch_all(pool)
    .await?;
    if !due.is_empty() && !has_permanent_organisation(pool, shared_slug).await? {
        tracing::error!(due = due.len(), "expired demo organisations are NOT dropped: no permanent organisation exists, so one of these may be yours. Run `atlas-api demo keep <address>` for it (docs/deploy/organisations.md)");
        return Ok(Swept::default());
    }
    let mut out = Swept::default();
    for (id, slug) in due {
        match drop_tenant(pool, id).await {
            Ok(_) => {
                tracing::info!(tenant = %id, %slug, "expired demo organisation dropped with all its data");
                out.dropped.push((id, slug));
            }
            Err(e) => {
                tracing::error!(tenant = %id, %slug, error = %e, "could not drop an expired demo organisation; it is tried again at the next sweep");
                out.failed.push((id, slug, e.to_string()));
            }
        }
    }
    Ok(out)
}

/// `atlas-api demo drop`: removes an organisation by address (false when there is none). Only the shared demo organisation or an
/// organisation that expires may be dropped, unless `force`: a mistyped address must not delete a permanent organisation.
pub async fn drop_by_slug(
    pool: &PgPool,
    slug: &str,
    shared_slug: &str,
    force: bool,
) -> Result<bool> {
    let row: Option<(Uuid, bool)> =
        sqlx::query_as("SELECT id, expires_at IS NOT NULL FROM tenants WHERE slug = $1")
            .bind(slug)
            .fetch_optional(pool)
            .await?;
    let Some((id, expires)) = row else {
        return Ok(false);
    };
    if !(force || expires || slug == shared_slug) {
        return Err(NativeError::Conflict(format!(
            "{slug} is a permanent organisation, not the shared demo organisation ({shared_slug}) and it does not expire: refusing (use --force if you really mean it)"
        )));
    }
    let gone = drop_tenant(pool, id).await?;
    tracing::warn!(tenant = %id, %slug, "organisation dropped by the operator");
    Ok(gone)
}

/// Turns the organisation just seeded at `from_slug` into the shared demo organisation: it takes the shared address, never
/// expires, and its seeded accounts can no longer sign in (the seed's passwords are in the repository), so the only way in is
/// "Try with demo data". `from_slug` must be an expiring organisation (what the seed makes in demo mode) unless `force`.
async fn adopt_in(
    c: &mut PgConnection,
    from_slug: &str,
    shared_slug: &str,
    force: bool,
) -> Result<Uuid> {
    let taken: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM tenants WHERE slug = $1)")
        .bind(shared_slug)
        .fetch_one(&mut *c)
        .await?;
    if taken {
        return Err(NativeError::Conflict(format!(
            "the address {shared_slug} is already in use: run `demo drop` first, or use `demo replace`"
        )));
    }
    let from: Option<bool> =
        sqlx::query_scalar("SELECT expires_at IS NOT NULL FROM tenants WHERE slug = $1")
            .bind(from_slug)
            .fetch_optional(&mut *c)
            .await?;
    match from {
        None => return Err(NativeError::Conflict(format!("no organisation with the address {from_slug}"))),
        Some(false) if !force => {
            return Err(NativeError::Conflict(format!(
                "{from_slug} does not expire, so it is not a freshly seeded demo organisation: refusing (use --force if you really mean it)"
            )))
        }
        Some(_) => {}
    }
    let id: Uuid = sqlx::query_scalar(
        "UPDATE tenants SET slug = $2, expires_at = NULL, max_users = NULL WHERE slug = $1 RETURNING id",
    )
    .bind(from_slug)
    .bind(shared_slug)
    .fetch_one(&mut *c)
    .await?;
    sqlx::query("DELETE FROM user_credentials WHERE tenant_id = $1")
        .bind(id)
        .execute(&mut *c)
        .await?;
    sqlx::query("UPDATE auth_sessions SET revoked_at = now(), revoked_reason = 'deactivated' WHERE tenant_id = $1 AND revoked_at IS NULL")
        .bind(id)
        .execute(&mut *c)
        .await?;
    // Nothing the seed organisation held (or a stranger planted in it before this ran) may stay live in the shared one: outbound
    // webhooks off, mail and AI settings and custom domains gone, open invitations, reset links and partner invitations void,
    // and nobody can join by address. The administrator of the demo sets up what they want afterwards.
    for sql in [
        "UPDATE webhook_endpoints SET active = false WHERE tenant_id = $1",
        "DELETE FROM email_settings WHERE tenant_id = $1",
        "DELETE FROM ai_settings WHERE tenant_id = $1",
        "DELETE FROM tenant_domains WHERE tenant_id = $1",
        "DELETE FROM mail_outbox WHERE tenant_id = $1",
        "DELETE FROM password_resets WHERE tenant_id = $1",
        "DELETE FROM user_mfa_recovery WHERE tenant_id = $1",
        "DELETE FROM user_mfa WHERE tenant_id = $1",
        "UPDATE invitations SET revoked_at = now() WHERE tenant_id = $1 AND accepted_at IS NULL AND revoked_at IS NULL",
        "UPDATE partner_links SET status = 'revoked', token_hash = NULL WHERE tenant_id = $1 AND status IN ('invited', 'active')",
        "UPDATE tenants SET join_policy = 'none' WHERE id = $1",
    ] {
        sqlx::query(sql).bind(id).execute(&mut *c).await?;
    }
    Ok(id)
}

/// `atlas-api demo adopt <from>`.
pub async fn adopt_shared(
    pool: &PgPool,
    from_slug: &str,
    shared_slug: &str,
    force: bool,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    let id = adopt_in(&mut tx, from_slug, shared_slug, force).await?;
    tx.commit().await?;
    tracing::warn!(tenant = %id, slug = %shared_slug, "organisation adopted as the shared demo organisation");
    Ok(())
}

/// `atlas-api demo replace <from>`: drops the current shared demo organisation (if any) and adopts `from_slug` in its place, in
/// ONE transaction: a failure anywhere leaves the old demo exactly as it was.
pub async fn replace_shared(
    pool: &PgPool,
    from_slug: &str,
    shared_slug: &str,
    force: bool,
) -> Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('atlas.demo.shared'))")
        .execute(&mut *tx)
        .await?;
    let old: Option<Uuid> = sqlx::query_scalar("SELECT id FROM tenants WHERE slug = $1")
        .bind(shared_slug)
        .fetch_optional(&mut *tx)
        .await?;
    if let Some(old) = old {
        drop_in(&mut tx, old).await?;
        tracing::warn!(tenant = %old, slug = %shared_slug, "shared demo organisation replaced");
    }
    let id = adopt_in(&mut tx, from_slug, shared_slug, force).await?;
    tx.commit().await?;
    tracing::warn!(tenant = %id, slug = %shared_slug, "organisation adopted as the shared demo organisation");
    Ok(())
}
