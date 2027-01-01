//! The organisation's own settings (ADR 0022): name, address (slug), custom domains with their DNS proof, and how people
//! may join by email domain. Everything runs in the caller's tenant transaction and audits what it changes. The DNS lookup
//! itself is not here (it is network I/O): the API does it between `domain_to_verify` and `mark_domain_verified`.
use atlas_audit::Actor;
use atlas_errors::{validate, ApiError};
use atlas_identity::org;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

const MAX_DOMAINS: i64 = 5;
const MAX_EMAIL_DOMAINS: usize = 10;

fn bad(m: &str) -> ApiError {
    ApiError::Validation(m.into())
}

fn unique(e: sqlx::Error, message: &str) -> ApiError {
    match e.as_database_error().and_then(|d| d.code()).as_deref() {
        Some("23505") => ApiError::Conflict(message.into()),
        _ => e.into(),
    }
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct OrgSettings {
    pub name: String,
    /// The organisation's address `<slug>.<base domain>`. Null for an organisation created by script until one is set.
    pub slug: Option<String>,
    /// `none`, `request` or `auto`.
    pub join_policy: String,
    /// The role people who join get.
    pub join_role_id: Option<Uuid>,
    /// Email domains (for example `acme.com`) whose owners may ask to join.
    pub allowed_email_domains: Vec<String>,
}

pub async fn get(c: &mut PgConnection) -> Result<OrgSettings, ApiError> {
    Ok(sqlx::query_as(
        "SELECT name, slug, join_policy, join_role_id, allowed_email_domains FROM tenants",
    )
    .fetch_one(c)
    .await?)
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SettingsPatch {
    pub name: Option<String>,
    pub slug: Option<String>,
    pub join_policy: Option<String>,
    pub join_role_id: Option<Uuid>,
    pub allowed_email_domains: Option<Vec<String>>,
}

/// An email domain a join policy may list: a plain host name, no `@`.
fn email_domain(raw: &str) -> Result<String, ApiError> {
    let d = raw.trim().trim_start_matches('@').to_lowercase();
    match org::normalise_host(&d) {
        Some(h) if h == d && h.contains('.') && !raw.contains(':') => Ok(h),
        _ => Err(bad("email domains look like acme.com")),
    }
}

/// A role people may not join into: one that can manage people or the organisation, or that does not exist here.
async fn role_is_powerful(c: &mut PgConnection, role: Uuid) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM role_permissions WHERE role_id = $1 AND permission_code IN ('user.write', 'organisation.manage', 'role.write'))
             OR NOT EXISTS (SELECT 1 FROM roles WHERE id = $1)",
    )
    .bind(role)
    .fetch_one(c)
    .await?)
}

/// Changes name, address or joining rules. `auto_available` says whether email ownership can be proven on this installation;
/// without it the policy `auto` is refused. The default role may not be one that can manage people or the organisation.
pub async fn update(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    patch: SettingsPatch,
    auto_available: bool,
) -> Result<OrgSettings, ApiError> {
    let now = get(&mut *c).await?;
    let name = match &patch.name {
        Some(n) => validate::name(n, 200)?,
        None => now.name.clone(),
    };
    let slug = match &patch.slug {
        Some(s) => Some(org::validate_slug(s).map_err(ApiError::Validation)?),
        None => now.slug.clone(),
    };
    let policy = patch.join_policy.clone().unwrap_or(now.join_policy.clone());
    if !["none", "request", "auto"].contains(&policy.as_str()) {
        return Err(bad("join policy must be none, request or auto"));
    }
    if policy == "auto" && !auto_available {
        return Err(bad("automatic joining needs email verification, which this installation cannot send yet; use \"request\" so an administrator approves each person"));
    }
    let domains = match &patch.allowed_email_domains {
        Some(d) => {
            let mut v = d
                .iter()
                .map(|x| email_domain(x))
                .collect::<Result<Vec<_>, _>>()?;
            v.sort();
            v.dedup();
            if v.len() > MAX_EMAIL_DOMAINS {
                return Err(bad("at most 10 email domains"));
            }
            v
        }
        None => now.allowed_email_domains.clone(),
    };
    let role = patch.join_role_id.or(now.join_role_id);
    if policy != "none" {
        if domains.is_empty() {
            return Err(bad("add at least one email domain before people can join"));
        }
        let role = role.ok_or_else(|| bad("choose the role people get when they join"))?;
        if role_is_powerful(&mut *c, role).await? {
            return Err(bad(
                "choose a role that cannot manage people or the organisation, and that exists",
            ));
        }
    }
    sqlx::query("UPDATE tenants SET name = $1, slug = $2, join_policy = $3, join_role_id = $4, allowed_email_domains = $5")
        .bind(&name)
        .bind(&slug)
        .bind(&policy)
        .bind(role)
        .bind(&domains)
        .execute(&mut *c)
        .await
        .map_err(|e| unique(e, "that address is already taken; choose another"))?;
    let after = get(&mut *c).await?;
    let tenant: Uuid = sqlx::query_scalar("SELECT id FROM tenants")
        .fetch_one(&mut *c)
        .await?;
    actor
        .record(
            &mut *c,
            "organisation.updated",
            "organisation",
            tenant,
            serde_json::json!({ "name": after.name, "slug": after.slug, "was_slug": now.slug, "join_policy": after.join_policy, "domains": after.allowed_email_domains }),
        )
        .await?;
    Ok(after)
}

/// Deletes the caller's organisation (ADR 0046): a soft delete done by the `organisation_delete()` function (it also ends partner
/// links and sessions). `confirm` must equal the organisation's name exactly (after trimming); the audit entry is written first,
/// in the same transaction, so a failure leaves neither. The caller must not use the transaction's tenant afterwards.
pub async fn delete(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    confirm: &str,
) -> Result<(), ApiError> {
    let now = get(&mut *c).await?;
    if confirm.trim() != now.name {
        return Err(ApiError::invalid(
            "confirm",
            "type the organisation's exact name to delete it",
        ));
    }
    let tenant: Uuid = sqlx::query_scalar("SELECT id FROM tenants")
        .fetch_one(&mut *c)
        .await?;
    actor
        .record(
            &mut *c,
            "organisation.deleted",
            "organisation",
            tenant,
            serde_json::json!({ "name": now.name, "slug": now.slug }),
        )
        .await?;
    sqlx::query("SELECT organisation_delete()")
        .execute(&mut *c)
        .await
        .map_err(
            |e| match e.as_database_error().and_then(|d| d.code()).as_deref() {
                Some("PA004") => ApiError::NotFound("organisation"),
                _ => e.into(),
            },
        )?;
    Ok(())
}

// ---- custom domains ----

#[derive(Debug, Serialize, ToSchema)]
pub struct DomainView {
    pub id: Uuid,
    pub domain: String,
    pub verified: bool,
    pub verified_at: Option<DateTime<Utc>>,
    /// The DNS TXT record to publish: this name ...
    pub record_name: String,
    /// ... with this value.
    pub record_value: String,
}

type DomainRow = (Uuid, String, String, Option<DateTime<Utc>>);

fn view((id, domain, token, verified_at): DomainRow) -> DomainView {
    DomainView {
        id,
        record_name: format!("_atlas-verify.{domain}"),
        domain,
        verified: verified_at.is_some(),
        verified_at,
        record_value: token,
    }
}

pub async fn list_domains(c: &mut PgConnection) -> Result<Vec<DomainView>, ApiError> {
    let rows: Vec<DomainRow> = sqlx::query_as("SELECT id, domain, verify_token, verified_at FROM tenant_domains ORDER BY created_at, domain")
        .fetch_all(c)
        .await?;
    Ok(rows.into_iter().map(view).collect())
}

/// Claims a custom domain (unverified, with a fresh random token). Anyone may claim a name; only a verified claim counts.
pub async fn add_domain(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    raw: &str,
    base: Option<&str>,
) -> Result<DomainView, ApiError> {
    let domain = org::validate_domain(raw, base).map_err(ApiError::Validation)?;
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM tenant_domains")
        .fetch_one(&mut *c)
        .await?;
    if n >= MAX_DOMAINS {
        return Err(ApiError::Conflict(
            "an organisation can have at most 5 custom domains".into(),
        ));
    }
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    // ON CONFLICT keeps the transaction usable after a repeat.
    let row: Option<DomainRow> = sqlx::query_as(
        "INSERT INTO tenant_domains (tenant_id, domain, verify_token) VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2)
         ON CONFLICT (tenant_id, domain) DO NOTHING RETURNING id, domain, verify_token, verified_at",
    )
    .bind(&domain)
    .bind(&token)
    .fetch_optional(&mut *c)
    .await?;
    let row =
        row.ok_or_else(|| ApiError::Conflict("this domain is already on your list".into()))?;
    actor
        .record(
            &mut *c,
            "domain.added",
            "tenant_domain",
            row.0,
            serde_json::json!({ "domain": domain }),
        )
        .await?;
    Ok(view(row))
}

pub async fn remove_domain(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
) -> Result<(), ApiError> {
    let domain: Option<String> =
        sqlx::query_scalar("DELETE FROM tenant_domains WHERE id = $1 RETURNING domain")
            .bind(id)
            .fetch_optional(&mut *c)
            .await?;
    let domain = domain.ok_or(ApiError::NotFound("domain"))?;
    actor
        .record(
            &mut *c,
            "domain.removed",
            "tenant_domain",
            id,
            serde_json::json!({ "domain": domain }),
        )
        .await?;
    Ok(())
}

/// What the API needs to check DNS: (domain, token, already verified).
pub async fn domain_to_verify(
    c: &mut PgConnection,
    id: Uuid,
) -> Result<(String, String, bool), ApiError> {
    let r: Option<(String, String, Option<DateTime<Utc>>)> = sqlx::query_as(
        "SELECT domain, verify_token, verified_at FROM tenant_domains WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(c)
    .await?;
    let (d, t, v) = r.ok_or(ApiError::NotFound("domain"))?;
    Ok((d, t, v.is_some()))
}

/// Marks the domain verified after the DNS proof was seen (or by an operator). 409 when another organisation verified it first.
pub async fn mark_domain_verified(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    how: &str,
) -> Result<DomainView, ApiError> {
    let row: Option<DomainRow> = sqlx::query_as(
        "UPDATE tenant_domains SET verified_at = COALESCE(verified_at, now()) WHERE id = $1 RETURNING id, domain, verify_token, verified_at",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await
    .map_err(|e| unique(e, "another organisation has already verified this domain"))?;
    let row = row.ok_or(ApiError::NotFound("domain"))?;
    actor
        .record(
            &mut *c,
            "domain.verified",
            "tenant_domain",
            id,
            serde_json::json!({ "domain": row.1, "how": how }),
        )
        .await?;
    Ok(view(row))
}

// ---- join requests ----

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct JoinRequest {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub created_at: DateTime<Utc>,
}

/// Open requests, oldest first.
pub async fn list_requests(c: &mut PgConnection) -> Result<Vec<JoinRequest>, ApiError> {
    Ok(sqlx::query_as("SELECT id, email, display_name, created_at FROM join_requests WHERE status = 'pending' ORDER BY created_at").fetch_all(c).await?)
}

/// Approves a request: creates the user with the organisation's default role and the password they chose, in one transaction.
/// `issuer` is the identity issuer recorded on the user. 409 when the email has an account by now or no default role is set.
pub async fn approve_request(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    issuer: &str,
) -> Result<Uuid, ApiError> {
    let req: Option<(String, String)> =
        sqlx::query_as("SELECT email, display_name FROM join_requests WHERE id = $1 AND status = 'pending' FOR UPDATE").bind(id).fetch_optional(&mut *c).await?;
    let (email, name) = req.ok_or(ApiError::NotFound("request"))?;
    let role: Option<Uuid> = sqlx::query_scalar("SELECT join_role_id FROM tenants")
        .fetch_one(&mut *c)
        .await?;
    let role = role.ok_or_else(|| {
        ApiError::Conflict(
            "choose the role people get when they join first (Administration > Organisation)"
                .into(),
        )
    })?;
    // The same rule every role-granting path keeps: an approver may only hand out what they hold themselves. The default role
    // is also checked again for powers it may have gained since the policy was saved.
    atlas_administration::lock_tenant(&mut *c).await?;
    atlas_administration::check_assignable(&mut *c, actor.user_id, &[role]).await?;
    if role_is_powerful(&mut *c, role).await? {
        return Err(ApiError::Conflict("the default role for people who join can now manage people; choose another in Administration > Organisation".into()));
    }
    let user: Uuid = sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject, email, display_name) VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4) RETURNING id",
    )
    .bind(issuer)
    .bind(Uuid::new_v4().to_string())
    .bind(&email)
    .bind(&name)
    .fetch_one(&mut *c)
    .await
    .map_err(|e| unique(e, "this email already has an account"))?;
    sqlx::query("INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2)")
        .bind(user)
        .bind(role)
        .execute(&mut *c)
        .await?;
    // The hash moves from the request to the credential without passing through this code.
    sqlx::query("INSERT INTO user_credentials (tenant_id, user_id, password_hash) SELECT tenant_id, $2, password_hash FROM join_requests WHERE id = $1")
        .bind(id)
        .bind(user)
        .execute(&mut *c)
        .await?;
    sqlx::query("UPDATE join_requests SET status = 'approved', decided_by = $2, decided_at = now(), password_hash = '$argon2id$approved' WHERE id = $1")
        .bind(id)
        .bind(actor.user_id)
        .execute(&mut *c)
        .await?;
    actor
        .record(
            &mut *c,
            "join_request.approved",
            "join_request",
            id,
            serde_json::json!({ "email": email, "user": user }),
        )
        .await?;
    Ok(user)
}

pub async fn reject_request(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
) -> Result<(), ApiError> {
    let email: Option<String> = sqlx::query_scalar(
        "UPDATE join_requests SET status = 'rejected', decided_by = $2, decided_at = now(), password_hash = '$argon2id$rejected'
         WHERE id = $1 AND status = 'pending' RETURNING email",
    )
    .bind(id)
    .bind(actor.user_id)
    .fetch_optional(&mut *c)
    .await?;
    let email = email.ok_or(ApiError::NotFound("request"))?;
    actor
        .record(
            &mut *c,
            "join_request.rejected",
            "join_request",
            id,
            serde_json::json!({ "email": email }),
        )
        .await?;
    Ok(())
}
