//! Self-service organisations (ADR 0022): creating a tenant with its first administrator, and asking to join an existing
//! one by email domain. Creating a tenant needs the owner connection (the app role cannot insert tenants), so sign-up runs in one
//! owner transaction that sets the tenant for the audit and session helpers: everything commits or nothing does.
use super::*;
use crate::org;

/// Sign-ups per client address per hour.
const SIGNUPS_PER_IP_PER_HOUR: i64 = 5;

pub struct SignupInput<'a> {
    pub organisation: &'a str,
    pub slug: &'a str,
    pub admin_name: &'a str,
    pub email: &'a str,
    pub password: &'a str,
}

fn name_ok(raw: &str, max: usize, what: &str) -> Result<String> {
    let v = raw.trim();
    if v.is_empty() || v.chars().count() > max || v.chars().any(char::is_control) {
        return Err(NativeError::Policy(format!(
            "{what} must be 1 to {max} characters"
        )));
    }
    Ok(v.to_owned())
}

fn email_ok(raw: &str) -> Result<String> {
    let e = norm(raw);
    let valid = e.len() >= 3
        && e.matches('@').count() == 1
        && !e.starts_with('@')
        && !e.ends_with('@')
        && !e.chars().any(|c| c.is_whitespace() || c.is_control())
        && e.rsplit('@')
            .next()
            .is_some_and(|d| d.contains('.') && !d.starts_with('.') && !d.ends_with('.'));
    if valid {
        Ok(e)
    } else {
        Err(NativeError::Policy("enter a valid email address".into()))
    }
}

/// Which input `signup_with` refuses first (the same checks, in the same order), as its JSON key, so the web form can mark it.
pub fn invalid_field(input: &SignupInput<'_>) -> Option<&'static str> {
    if name_ok(input.organisation, 200, "").is_err() {
        Some("organisation")
    } else if org::validate_slug(input.slug).is_err() {
        Some("slug")
    } else if name_ok(input.admin_name, 100, "").is_err() {
        Some("admin_name")
    } else if email_ok(input.email).is_err() {
        Some("email")
    } else if password::check_policy(
        input.password,
        &norm(input.email),
        Some(input.admin_name.trim()),
    )
    .is_err()
    {
        Some("password")
    } else {
        None
    }
}

/// Every sign-up attempt from a real client address counts, whatever its outcome: 5 an hour.
async fn signup_limit(pool: &PgPool, ctx: &ClientCtx<'_>) -> Result<()> {
    if !ctx.limit_by_ip {
        return Ok(());
    }
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM login_attempts WHERE kind = 'signup' AND ip = $1 AND at > now() - interval '1 hour'")
        .bind(ctx.ip)
        .fetch_one(pool)
        .await?;
    if n >= SIGNUPS_PER_IP_PER_HOUR {
        return Err(NativeError::Locked);
    }
    limit_record(pool, "signup", ctx.ip, ctx.ip, true).await;
    Ok(())
}

/// True while no organisation exists: a new install may always create its first one (single use by construction).
pub async fn no_organisations(pool: &PgPool) -> Result<bool> {
    Ok(
        !sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM tenants)")
            .fetch_one(pool)
            .await?,
    )
}

/// Creates an organisation, its standard roles, its first administrator (with a native password) and a session, atomically.
/// The caller has already decided that sign-up is allowed (mode, invite code); this enforces the limits and the data rules.
/// No company is made: the setup wizard creates it (ADR 0022).
pub async fn signup(
    pool: &PgPool,
    signer: &Signer,
    input: SignupInput<'_>,
    daily_cap: i64,
    ctx: &ClientCtx<'_>,
) -> Result<Issued> {
    signup_with(pool, signer, input, daily_cap, None, ctx).await
}

/// What an organisation made in demo mode is held to (ADR 0042).
#[derive(Clone, Copy, Debug)]
pub struct DemoOrg {
    /// The organisation is dropped this many days after it is made.
    pub days: i64,
    /// Organisations that have not expired yet, across the installation.
    pub max_orgs: i64,
    /// Users the organisation may have.
    pub max_users: i32,
    /// Demo organisations made in the last hour across all addresses (the throttle that works without a usable client address).
    pub max_per_hour: i64,
}

/// `signup`, and in demo mode (`demo` is Some) an organisation that expires and is capped.
pub async fn signup_with(
    pool: &PgPool,
    signer: &Signer,
    input: SignupInput<'_>,
    daily_cap: i64,
    demo: Option<DemoOrg>,
    ctx: &ClientCtx<'_>,
) -> Result<Issued> {
    signup_limit(pool, ctx).await?;
    let organisation = name_ok(input.organisation, 200, "the organisation name")?;
    let slug = org::validate_slug(input.slug).map_err(NativeError::Policy)?;
    let admin_name = name_ok(input.admin_name, 100, "your name")?;
    let email = email_ok(input.email)?;
    password::check_policy(input.password, &email, Some(&admin_name))
        .map_err(NativeError::Policy)?;
    let today: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM tenants WHERE created_at > now() - interval '24 hours'",
    )
    .fetch_one(pool)
    .await?;
    if today >= daily_cap {
        return Err(NativeError::Policy(
            "new organisations are paused for today; try again tomorrow".into(),
        ));
    }
    let hash = hash_password(input.password).await?;

    let mut tx = pool.begin().await?;
    if let Some(d) = demo {
        // One at a time, so two sign-ups cannot both see room for one more.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext('atlas.demo.orgs'))")
            .execute(&mut *tx)
            .await?;
        let live: i64 = sqlx::query_scalar("SELECT count(*) FROM tenants WHERE expires_at > now()")
            .fetch_one(&mut *tx)
            .await?;
        let hour: i64 = sqlx::query_scalar("SELECT count(*) FROM tenants WHERE expires_at IS NOT NULL AND created_at > now() - interval '1 hour'")
            .fetch_one(&mut *tx)
            .await?;
        if hour >= d.max_per_hour {
            return Err(NativeError::Unavailable(
                "Too many organisations are being made right now. Try again in a few minutes."
                    .into(),
            ));
        }
        if live >= d.max_orgs {
            return Err(NativeError::Unavailable(
                "The demo is full right now. Try again later, or use \"Try with demo data\" instead.".into(),
            ));
        }
    }
    let tenant: Uuid =
        sqlx::query_scalar("INSERT INTO tenants (name, slug, expires_at, max_users) VALUES ($1, $2, now() + make_interval(days => $3), $4) RETURNING id")
            .bind(&organisation)
            .bind(&slug)
            .bind(demo.map(|d| d.days as i32))
            .bind(demo.map(|d| d.max_users))
            .fetch_one(&mut *tx)
            .await
            .map_err(|e| taken(e, "that address is already taken; choose another"))?;
    // From here the helpers (audit, session) read the tenant from the transaction, as in every request.
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant.to_string())
        .execute(&mut *tx)
        .await?;
    sqlx::query("SELECT atlas_seed_standard_roles($1)")
        .bind(tenant)
        .execute(&mut *tx)
        .await?;
    let subject = Uuid::new_v4().to_string();
    let user: Uuid = sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject, email, display_name) VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(tenant)
    .bind(signer.issuer())
    .bind(&subject)
    .bind(&email)
    .bind(&admin_name)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| taken(e, "an account with that email already exists; sign in instead"))?;
    sqlx::query(
        "INSERT INTO user_roles (tenant_id, user_id, role_id)
         SELECT $1, $2, id FROM roles WHERE tenant_id = $1 AND name = 'admin' AND standard",
    )
    .bind(tenant)
    .bind(user)
    .execute(&mut *tx)
    .await?;
    store_credential(&mut tx, user, &hash, false).await?;
    audit(
        &mut tx,
        user,
        "organisation.signed_up",
        ctx.request_id,
        serde_json::json!({ "slug": slug }),
    )
    .await?;
    let (session_id, refresh_token) = create_session(&mut tx, user, false, ctx).await?;
    audit(
        &mut tx,
        user,
        "auth.login",
        ctx.request_id,
        serde_json::json!({ "session": session_id.to_string(), "via": "signup" }),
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
        Some(admin_name),
    )
}

/// A unique violation is a clash the person can fix; anything else is ours.
fn taken(e: sqlx::Error, message: &str) -> NativeError {
    match e.as_database_error().and_then(|d| d.code()).as_deref() {
        Some("23505") => NativeError::Conflict(message.into()),
        _ => e.into(),
    }
}

/// What came of asking to join an organisation.
#[derive(Debug, PartialEq, Eq)]
pub enum Joined {
    /// An administrator has to approve (policy `request`).
    Pending,
    /// The person is a member now (policy `auto`, email verified).
    Member,
}

const JOIN_REFUSED: &str = "this organisation does not accept requests for that email address";

/// Asks to join the organisation `slug` with a password of one's own. Allowed only when its policy is `request` or `auto` and
/// the email's domain is on its list; every other case answers the same refusal. `request` stores a pending request (no user
/// yet, so no sign-in); `auto` makes the user at once, but only when `email_verified` (the API passes false until a mailer exists).
#[allow(clippy::too_many_arguments)]
pub async fn request_join(
    pool: &PgPool,
    issuer: &str,
    slug: &str,
    name: &str,
    email: &str,
    password: &str,
    email_verified: bool,
    ctx: &ClientCtx<'_>,
) -> Result<Joined> {
    signup_limit(pool, ctx).await?;
    let name = name_ok(name, 100, "your name")?;
    let email = email_ok(email)?;
    password::check_policy(password, &email, Some(&name)).map_err(NativeError::Policy)?;
    let t: Option<(Uuid, String, Option<Uuid>, Vec<String>)> = sqlx::query_as(
        "SELECT id, join_policy, join_role_id, allowed_email_domains FROM tenants WHERE slug = $1 AND deleted_at IS NULL",
    )
    .bind(slug.trim().to_lowercase())
    .fetch_optional(pool)
    .await?;
    let domain = email.rsplit('@').next().unwrap_or("");
    let Some((tenant, policy, role, _)) =
        t.filter(|(_, p, r, d)| p != "none" && r.is_some() && d.iter().any(|x| x == domain))
    else {
        return Err(NativeError::Policy(JOIN_REFUSED.into()));
    };
    let hash = hash_password(password).await?;
    let mut tx = begin_tenant(pool, tenant).await?;
    if policy == "auto" && email_verified {
        let user: Uuid = sqlx::query_scalar(concat!(
            "INSERT INTO users (tenant_id, issuer, subject, email, display_name, email_verified_at) VALUES (", tenant!(), ", $1, $2, $3, $4, now()) RETURNING id"
        ))
        .bind(issuer)
        .bind(Uuid::new_v4().to_string())
        .bind(&email)
        .bind(&name)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| taken(e, "an account with that email already exists; sign in instead"))?;
        sqlx::query(concat!(
            "INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES (",
            tenant!(),
            ", $1, $2)"
        ))
        .bind(user)
        .bind(role)
        .execute(&mut *tx)
        .await?;
        store_credential(&mut tx, user, &hash, false).await?;
        audit(
            &mut tx,
            user,
            "user.joined",
            ctx.request_id,
            serde_json::json!({ "via": "email_domain" }),
        )
        .await?;
        tx.commit().await?;
        return Ok(Joined::Member);
    }
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM users WHERE issuer = $1 AND lower(email) = $2)",
    )
    .bind(issuer)
    .bind(&email)
    .fetch_one(&mut *tx)
    .await?;
    if exists {
        return Err(NativeError::Conflict(
            "an account with that email already exists; sign in instead".into(),
        ));
    }
    let id: Uuid = sqlx::query_scalar(concat!(
        "INSERT INTO join_requests (tenant_id, email, display_name, password_hash) VALUES (",
        tenant!(),
        ", $1, $2, $3) RETURNING id"
    ))
    .bind(&email)
    .bind(&name)
    .bind(&hash)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| {
        taken(
            e,
            "a request for that email is already waiting for approval",
        )
    })?;
    atlas_audit::record(
        &mut tx,
        Entry {
            actor: None,
            action: "join_request.created",
            entity_type: "join_request",
            entity_id: Some(id),
            request_id: ctx.request_id,
            metadata: serde_json::json!({}),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(Joined::Pending)
}
