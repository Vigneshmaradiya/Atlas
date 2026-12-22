//! User administration (ADR 0015). The identity provider owns credentials; this crate owns who belongs to the
//! tenant, which roles they hold and whether they are active. Every change is audited in the same transaction.
//!
//! Safety rules enforced here, not in the UI:
//! - an administrator may only hand out roles whose permissions they hold themselves (no escalation);
//! - nobody changes their own roles or deactivates themselves;
//! - the last active person able to manage users cannot be removed (changes are serialised per tenant).

pub mod dashboards;
pub mod glossary;
pub mod reports;
pub mod saved_reports;
pub mod saved_views;
pub mod signature;

use atlas_audit::{record, Actor, Entry};
use atlas_errors::{validate, ApiError};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use std::collections::HashSet;
use utoipa::ToSchema;
use uuid::Uuid;

/// The permission that makes someone an administrator: the last active holder is protected.
pub const MANAGE_USERS: &str = "user.write";

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct UserRow {
    pub id: Uuid,
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub active: bool,
    /// Role names, sorted.
    pub roles: Vec<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct RoleRow {
    pub id: Uuid,
    pub name: String,
    /// The built-in roles, which cannot be changed. Duplicate one to customise it.
    pub standard: bool,
    /// Permission codes, sorted.
    pub permissions: Vec<String>,
}

/// A person to add.
#[derive(Debug, Deserialize, ToSchema)]
pub struct NewUser {
    pub email: String,
    pub display_name: String,
    pub role_ids: Vec<Uuid>,
}

fn bad(m: &str) -> ApiError {
    ApiError::Validation(m.into())
}

/// The shared SELECT, as a macro so queries are joined at compile time (sqlx refuses runtime-built SQL).
macro_rules! user_select {
    () => {
        "SELECT u.id, u.email, u.display_name, u.active, u.created_at,
       COALESCE(array_agg(r.name ORDER BY r.name) FILTER (WHERE r.id IS NOT NULL), '{}') AS roles
     FROM users u
     LEFT JOIN user_roles ur ON ur.user_id = u.id
     LEFT JOIN roles r ON r.tenant_id = ur.tenant_id AND r.id = ur.role_id"
    };
}

/// Filters, sorting and paging for `list_users`. `q` matches name or email (case-insensitive).
#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct UserListParams {
    pub q: Option<String>,
    /// true for active people only, false for inactive only; leave out for both.
    pub active: Option<bool>,
    /// 1-200, default 25.
    pub limit: Option<i64>,
    /// Default 0.
    pub offset: Option<i64>,
    /// name, email, status or created. Default: name.
    pub sort: Option<String>,
    /// asc (default) or desc.
    pub dir: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UserPage {
    pub items: Vec<UserRow>,
    /// People matching all filters, ignoring paging.
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
    /// Active and inactive people matching `q` only, for the tabs above the list.
    pub active_count: i64,
    pub inactive_count: i64,
}

pub async fn list_users(c: &mut PgConnection, p: &UserListParams) -> Result<UserPage, ApiError> {
    let limit = p.limit.unwrap_or(25);
    let offset = p.offset.unwrap_or(0);
    if !(1..=200).contains(&limit) || offset < 0 {
        return Err(bad("limit must be 1-200 and offset 0 or more"));
    }
    // The ORDER BY comes from this closed list, never from the request text.
    let direction = match p.dir.as_deref() {
        None | Some("asc") => "ASC",
        Some("desc") => "DESC",
        Some(_) => return Err(bad("dir must be asc or desc")),
    };
    let order = match p.sort.as_deref() {
        None | Some("name") => {
            format!("lower(COALESCE(u.display_name, u.email, '')) {direction}, u.created_at")
        }
        Some("email") => format!("lower(COALESCE(u.email, '')) {direction}, u.created_at"),
        Some("status") => {
            format!("u.active {direction}, lower(COALESCE(u.display_name, u.email, ''))")
        }
        Some("created") => format!("u.created_at {direction}"),
        Some(_) => return Err(bad("unknown sort column")),
    };
    let pattern = validate::like_pattern(p.q.as_deref());
    let (active_count, inactive_count): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE active), count(*) FILTER (WHERE NOT active) FROM users u
         WHERE ($1::text IS NULL OR u.display_name ILIKE $1 OR u.email ILIKE $1)",
    )
    .bind(&pattern)
    .fetch_one(&mut *c)
    .await?;
    let total = match p.active {
        None => active_count + inactive_count,
        Some(true) => active_count,
        Some(false) => inactive_count,
    };
    // `order` is built only from the closed list above, so the formatted SQL carries no request text.
    let sql = format!(
        "{} WHERE ($1::text IS NULL OR u.display_name ILIKE $1 OR u.email ILIKE $1)
           AND ($2::bool IS NULL OR u.active = $2)
         GROUP BY u.id ORDER BY {order} LIMIT $3 OFFSET $4",
        user_select!()
    );
    let items = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(&pattern)
        .bind(p.active)
        .bind(limit)
        .bind(offset)
        .fetch_all(&mut *c)
        .await?;
    Ok(UserPage {
        items,
        total,
        limit,
        offset,
        active_count,
        inactive_count,
    })
}

pub async fn get_user(c: &mut PgConnection, id: Uuid) -> Result<UserRow, ApiError> {
    sqlx::query_as(concat!(user_select!(), " WHERE u.id = $1 GROUP BY u.id"))
        .bind(id)
        .fetch_optional(c)
        .await?
        .ok_or(ApiError::NotFound("user"))
}

macro_rules! role_select {
    ($tail:literal) => {
        concat!(
            "SELECT r.id, r.name, r.standard,
                    COALESCE(array_agg(rp.permission_code ORDER BY rp.permission_code) FILTER (WHERE rp.role_id IS NOT NULL), '{}') AS permissions
             FROM roles r LEFT JOIN role_permissions rp ON rp.tenant_id = r.tenant_id AND rp.role_id = r.id ",
            $tail
        )
    };
}

pub async fn list_roles(c: &mut PgConnection) -> Result<Vec<RoleRow>, ApiError> {
    Ok(
        sqlx::query_as(role_select!("GROUP BY r.id ORDER BY r.name"))
            .fetch_all(c)
            .await?,
    )
}

async fn get_role(c: &mut PgConnection, id: Uuid) -> Result<RoleRow, ApiError> {
    sqlx::query_as(role_select!("WHERE r.id = $1 GROUP BY r.id"))
        .bind(id)
        .fetch_optional(c)
        .await?
        .ok_or(ApiError::NotFound("role"))
}

/// Every permission code that exists, for building a role.
pub async fn list_permissions(c: &mut PgConnection) -> Result<Vec<String>, ApiError> {
    Ok(
        sqlx::query_scalar("SELECT code FROM permissions ORDER BY code")
            .fetch_all(c)
            .await?,
    )
}

/// A custom role to create or the new contents of one.
#[derive(Debug, Deserialize, ToSchema)]
pub struct RoleInput {
    pub name: String,
    pub permissions: Vec<String>,
}

fn clean_role(input: &RoleInput) -> Result<(String, Vec<String>), ApiError> {
    let name = trimmed(&input.name, "name", 60)?;
    let mut perms = input.permissions.clone();
    perms.sort();
    perms.dedup();
    if perms.is_empty() {
        return Err(bad("choose at least one permission"));
    }
    Ok((name, perms))
}

/// Nobody hands out more than they hold, so every permission named must be one the caller's own roles grant.
fn within(held: &HashSet<String>, perms: &[String]) -> Result<(), ApiError> {
    if perms.iter().any(|p| !held.contains(p)) {
        return Err(ApiError::Forbidden);
    }
    Ok(())
}

async fn write_permissions(
    c: &mut PgConnection,
    role: Uuid,
    perms: &[String],
) -> Result<(), ApiError> {
    for p in perms {
        sqlx::query(
            "INSERT INTO role_permissions (tenant_id, role_id, permission_code)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2)",
        )
        .bind(role)
        .bind(p)
        .execute(&mut *c)
        .await
        .map_err(
            |e| match e.as_database_error().and_then(|d| d.code()).as_deref() {
                Some("23503") => bad(&format!("{p} is not a permission")),
                _ => e.into(),
            },
        )?;
    }
    Ok(())
}

pub async fn create_role(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: RoleInput,
) -> Result<RoleRow, ApiError> {
    let (name, perms) = clean_role(&input)?;
    lock_tenant(&mut *c).await?;
    within(&grants_of(&mut *c, actor.user_id).await?, &perms)?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO roles (tenant_id, name) VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1) RETURNING id",
    )
    .bind(&name)
    .fetch_one(&mut *c)
    .await
    .map_err(|e| match e.as_database_error().and_then(|d| d.code()).as_deref() {
        Some("23505") => ApiError::Conflict("a role with this name already exists".into()),
        _ => e.into(),
    })?;
    write_permissions(&mut *c, id, &perms).await?;
    audit_as(
        c,
        actor,
        "role",
        "role.created",
        id,
        serde_json::json!({ "name": name, "permissions": perms }),
    )
    .await?;
    get_role(c, id).await
}

/// The role a change may touch: it exists in this tenant, is not built in, and is not one the caller holds.
async fn editable(c: &mut PgConnection, actor: &Actor<'_>, id: Uuid) -> Result<RoleRow, ApiError> {
    let role = get_role(&mut *c, id).await?;
    if role.standard {
        return Err(ApiError::Conflict(
            "built-in roles cannot be changed; duplicate it instead".into(),
        ));
    }
    let held: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM user_roles WHERE role_id = $1 AND user_id = $2)",
    )
    .bind(id)
    .bind(actor.user_id)
    .fetch_one(&mut *c)
    .await?;
    if held {
        return Err(ApiError::Forbidden); // nobody changes their own access
    }
    Ok(role)
}

async fn used_by_policy(c: &mut PgConnection, role: Uuid) -> Result<bool, ApiError> {
    Ok(
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM approval_policy_steps WHERE role_id = $1)",
        )
        .bind(role)
        .fetch_one(&mut *c)
        .await?,
    )
}

pub async fn update_role(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    input: RoleInput,
) -> Result<RoleRow, ApiError> {
    let (name, perms) = clean_role(&input)?;
    lock_tenant(&mut *c).await?;
    let old = editable(&mut *c, actor, id).await?;
    let held = grants_of(&mut *c, actor.user_id).await?;
    within(&held, &perms)?;
    within(&held, &old.permissions)?; // cannot edit a role that holds more than you do
    if !perms.iter().any(|p| p == "purchase_order.approve") && used_by_policy(&mut *c, id).await? {
        return Err(ApiError::Conflict(
            "an approval step uses this role, so it must keep purchase_order.approve".into(),
        ));
    }
    sqlx::query("UPDATE roles SET name = $2 WHERE id = $1")
        .bind(id)
        .bind(&name)
        .execute(&mut *c)
        .await
        .map_err(
            |e| match e.as_database_error().and_then(|d| d.code()).as_deref() {
                Some("23505") => ApiError::Conflict("a role with this name already exists".into()),
                _ => e.into(),
            },
        )?;
    sqlx::query("DELETE FROM role_permissions WHERE role_id = $1")
        .bind(id)
        .execute(&mut *c)
        .await?;
    write_permissions(&mut *c, id, &perms).await?;
    ensure_an_administrator_remains(&mut *c).await?;
    let added: Vec<_> = perms
        .iter()
        .filter(|p| !old.permissions.contains(p))
        .collect();
    let removed: Vec<_> = old
        .permissions
        .iter()
        .filter(|p| !perms.contains(p))
        .collect();
    audit_as(
        c,
        actor,
        "role",
        "role.updated",
        id,
        serde_json::json!({ "name": name, "added": added, "removed": removed }),
    )
    .await?;
    get_role(c, id).await
}

pub async fn delete_role(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
) -> Result<(), ApiError> {
    lock_tenant(&mut *c).await?;
    let old = editable(&mut *c, actor, id).await?;
    within(&grants_of(&mut *c, actor.user_id).await?, &old.permissions)?;
    if used_by_policy(&mut *c, id).await? {
        return Err(ApiError::Conflict(
            "an approval step uses this role; change the approval policy first".into(),
        ));
    }
    let people: i64 = sqlx::query_scalar("SELECT count(*) FROM user_roles WHERE role_id = $1")
        .bind(id)
        .fetch_one(&mut *c)
        .await?;
    if people > 0 {
        return Err(ApiError::Conflict(format!(
            "{people} {} still hold this role; change their roles first",
            if people == 1 { "person" } else { "people" }
        )));
    }
    sqlx::query("DELETE FROM role_permissions WHERE role_id = $1")
        .bind(id)
        .execute(&mut *c)
        .await?;
    sqlx::query("DELETE FROM roles WHERE id = $1")
        .bind(id)
        .execute(&mut *c)
        .await?;
    ensure_an_administrator_remains(&mut *c).await?;
    audit_as(
        c,
        actor,
        "role",
        "role.deleted",
        id,
        serde_json::json!({ "name": old.name }),
    )
    .await
}

/// The identity-provider account behind one of this tenant's users. Row-level security means a user of
/// another tenant is simply not found, so a provider action can never reach them.
pub async fn provider_account(
    c: &mut PgConnection,
    user_id: Uuid,
) -> Result<(String, String), ApiError> {
    sqlx::query_as("SELECT issuer, subject FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(c)
        .await?
        .ok_or(ApiError::NotFound("user"))
}

/// Serialises user-administration changes within the tenant, so two administrators cannot each remove
/// the other at the same moment and leave nobody in charge.
pub async fn lock_tenant(c: &mut PgConnection) -> Result<(), ApiError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext(current_setting('app.tenant_id', true)))")
        .execute(c)
        .await?;
    Ok(())
}

/// Roles must exist in this tenant, and the caller must hold every permission in them.
pub async fn check_assignable(
    c: &mut PgConnection,
    caller: Uuid,
    role_ids: &[Uuid],
) -> Result<Vec<String>, ApiError> {
    if role_ids.is_empty() {
        return Err(bad("choose at least one role"));
    }
    let roles: Vec<(String, Vec<String>)> = sqlx::query_as(
        "SELECT r.name, COALESCE(array_agg(rp.permission_code) FILTER (WHERE rp.role_id IS NOT NULL), '{}')
         FROM roles r LEFT JOIN role_permissions rp ON rp.tenant_id = r.tenant_id AND rp.role_id = r.id
         WHERE r.id = ANY($1) GROUP BY r.id, r.name",
    )
    .bind(role_ids)
    .fetch_all(&mut *c)
    .await?;
    let distinct: HashSet<_> = role_ids.iter().collect();
    if roles.len() != distinct.len() {
        return Err(bad("a chosen role does not exist"));
    }
    let held = grants_of(&mut *c, caller).await?;
    for (_, perms) in &roles {
        if perms.iter().any(|p| !held.contains(p)) {
            return Err(ApiError::Forbidden);
        }
    }
    let mut names: Vec<String> = roles.into_iter().map(|(n, _)| n).collect();
    names.sort();
    Ok(names)
}

/// What the caller's roles grant, whatever modules are switched on. Authorisation uses the narrower set of what works
/// right now; the no-escalation rule compares against this one, or switching a module off would block user administration.
async fn grants_of(c: &mut PgConnection, user_id: Uuid) -> Result<HashSet<String>, ApiError> {
    let codes: Vec<String> = sqlx::query_scalar(
        "SELECT rp.permission_code FROM user_roles ur
         JOIN role_permissions rp ON rp.role_id = ur.role_id AND rp.tenant_id = ur.tenant_id
         WHERE ur.user_id = $1",
    )
    .bind(user_id)
    .fetch_all(c)
    .await?;
    Ok(codes.into_iter().collect())
}

/// Someone must still be able to manage users after any change.
async fn ensure_an_administrator_remains(c: &mut PgConnection) -> Result<(), ApiError> {
    let n: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT u.id) FROM users u
         JOIN user_roles ur ON ur.user_id = u.id
         JOIN role_permissions rp ON rp.role_id = ur.role_id AND rp.tenant_id = ur.tenant_id
         WHERE u.active AND rp.permission_code = $1",
    )
    .bind(MANAGE_USERS)
    .fetch_one(c)
    .await?;
    if n == 0 {
        return Err(ApiError::Conflict(
            "at least one active administrator must remain".into(),
        ));
    }
    Ok(())
}

fn trimmed(v: &str, what: &str, max: usize) -> Result<String, ApiError> {
    let v = v.trim();
    if v.is_empty() || v.chars().count() > max {
        return Err(bad(&format!("{what} must be 1 to {max} characters")));
    }
    Ok(v.to_string())
}

/// Adds a user whose provider account (`issuer`, `subject`) already exists. The caller has created that
/// account first; if this fails the account is left without any Atlas access.
pub async fn create_user(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    issuer: &str,
    subject: &str,
    new: NewUser,
) -> Result<UserRow, ApiError> {
    let email = trimmed(&new.email, "email", 254)?.to_lowercase();
    if !email.contains('@') || email.starts_with('@') || email.ends_with('@') || email.contains(' ')
    {
        return Err(bad("enter a valid email address"));
    }
    let display_name = trimmed(&new.display_name, "name", 100)?;
    lock_tenant(&mut *c).await?;
    let role_names = check_assignable(&mut *c, actor.user_id, &new.role_ids).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject, email, display_name)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4) RETURNING id",
    )
    .bind(issuer)
    .bind(subject)
    .bind(&email)
    .bind(&display_name)
    .fetch_one(&mut *c)
    .await
    .map_err(|e| match e.as_database_error().and_then(|d| d.code()).as_deref() {
        Some("23505") => ApiError::Conflict("a user with this email already exists".into()),
        _ => e.into(),
    })?;
    for role in &new.role_ids {
        sqlx::query(
            "INSERT INTO user_roles (tenant_id, user_id, role_id)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2)",
        )
        .bind(id)
        .bind(role)
        .execute(&mut *c)
        .await?;
    }
    audit(
        c,
        actor,
        "user.created",
        id,
        serde_json::json!({ "email": email, "roles": role_names }),
    )
    .await?;
    get_user(c, id).await
}

/// Replaces the user's roles.
pub async fn set_user_roles(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    user_id: Uuid,
    role_ids: Vec<Uuid>,
) -> Result<UserRow, ApiError> {
    if user_id == actor.user_id {
        return Err(ApiError::Forbidden); // nobody changes their own access
    }
    lock_tenant(&mut *c).await?;
    get_user(&mut *c, user_id).await?; // 404 across tenants
    let names = check_assignable(&mut *c, actor.user_id, &role_ids).await?;
    sqlx::query("DELETE FROM user_roles WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *c)
        .await?;
    for role in &role_ids {
        sqlx::query(
            "INSERT INTO user_roles (tenant_id, user_id, role_id)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2)",
        )
        .bind(user_id)
        .bind(role)
        .execute(&mut *c)
        .await?;
    }
    ensure_an_administrator_remains(&mut *c).await?;
    audit(
        c,
        actor,
        "user.roles_changed",
        user_id,
        serde_json::json!({ "roles": names }),
    )
    .await?;
    get_user(c, user_id).await
}

/// Deactivates or reactivates a user. Never deletes: the audit trail keeps pointing at them.
pub async fn set_active(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    user_id: Uuid,
    active: bool,
) -> Result<UserRow, ApiError> {
    if user_id == actor.user_id {
        return Err(ApiError::Forbidden);
    }
    lock_tenant(&mut *c).await?;
    get_user(&mut *c, user_id).await?;
    sqlx::query("UPDATE users SET active = $2 WHERE id = $1")
        .bind(user_id)
        .bind(active)
        .execute(&mut *c)
        .await?;
    ensure_an_administrator_remains(&mut *c).await?;
    if !active {
        // Native sign-in (ADR 0046): a deactivated person's refresh sessions end with the deactivation.
        sqlx::query("UPDATE auth_sessions SET revoked_at = now(), revoked_reason = 'deactivated' WHERE user_id = $1 AND revoked_at IS NULL")
            .bind(user_id)
            .execute(&mut *c)
            .await?;
    }
    let action = if active {
        "user.activated"
    } else {
        "user.deactivated"
    };
    audit(c, actor, action, user_id, serde_json::json!({})).await?;
    get_user(c, user_id).await
}

/// The caller's language code (stored per user).
pub async fn user_language(c: &mut PgConnection, id: Uuid) -> Result<String, ApiError> {
    Ok(
        sqlx::query_scalar("SELECT language FROM users WHERE id = $1")
            .bind(id)
            .fetch_one(c)
            .await?,
    )
}

/// Changes the caller's own display name and language. Audited in the same transaction.
pub async fn update_profile(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    display_name: &str,
    language: &str,
) -> Result<UserRow, ApiError> {
    let name = display_name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(bad("the name must be 1 to 100 characters"));
    }
    // Only English exists today; add codes here when a translation ships.
    if language != "en" {
        return Err(bad("that language is not available yet"));
    }
    sqlx::query("UPDATE users SET display_name = $2, language = $3 WHERE id = $1")
        .bind(actor.user_id)
        .bind(name)
        .bind(language)
        .execute(&mut *c)
        .await?;
    audit(
        c,
        actor,
        "user.profile_updated",
        actor.user_id,
        serde_json::json!({ "language": language }),
    )
    .await?;
    get_user(c, actor.user_id).await
}

/// Writes an audit entry about a user, for actions whose effect lives in the identity provider (a password reset).
pub async fn record_event(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    action: &str,
    user_id: Uuid,
) -> Result<(), ApiError> {
    audit(c, actor, action, user_id, serde_json::json!({})).await
}

async fn audit(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    action: &str,
    id: Uuid,
    metadata: serde_json::Value,
) -> Result<(), ApiError> {
    audit_as(c, actor, "user", action, id, metadata).await
}

async fn audit_as(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    entity_type: &str,
    action: &str,
    id: Uuid,
    metadata: serde_json::Value,
) -> Result<(), ApiError> {
    record(
        c,
        Entry {
            actor: Some(actor.user_id),
            action,
            entity_type,
            entity_id: Some(id),
            request_id: Some(actor.request_id),
            metadata,
        },
    )
    .await?;
    Ok(())
}

/// A business module and whether this organisation has it on.
#[derive(Debug, Serialize, ToSchema)]
pub struct ModuleRow {
    pub id: String,
    pub label: String,
    pub enabled: bool,
    /// False for core modules, which are always on.
    pub switchable: bool,
    /// Modules that must be on for this one to work.
    pub requires: Vec<String>,
}

/// Every module with this tenant's setting (on unless switched off).
pub async fn list_modules(c: &mut PgConnection) -> Result<Vec<ModuleRow>, ApiError> {
    let off: Vec<String> =
        sqlx::query_scalar("SELECT module_id FROM tenant_modules WHERE NOT enabled")
            .fetch_all(c)
            .await?;
    Ok(atlas_identity::MODULES
        .iter()
        .map(|m| ModuleRow {
            id: m.id.into(),
            label: m.label.into(),
            enabled: !off.iter().any(|o| o == m.id),
            switchable: !m.core,
            requires: m.requires.iter().map(|r| r.to_string()).collect(),
        })
        .collect())
}

/// Switches a module on or off. Core modules cannot be switched; a module cannot be turned on while one it needs is off,
/// or off while another one that is on needs it.
pub async fn set_module(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    module_id: &str,
    enabled: bool,
) -> Result<Vec<ModuleRow>, ApiError> {
    let module = atlas_identity::module(module_id).ok_or(ApiError::NotFound("module"))?;
    if module.core {
        return Err(ApiError::Conflict(format!("{} is always on", module.label)));
    }
    lock_tenant(&mut *c).await?;
    let current = list_modules(&mut *c).await?;
    let on = |id: &str| current.iter().any(|m| m.id == id && m.enabled);
    if enabled {
        if let Some(missing) = module.requires.iter().find(|r| !on(r)) {
            return Err(ApiError::Conflict(format!(
                "turn on {} first; {} needs it",
                atlas_identity::module(missing).map_or(*missing, |m| m.label),
                module.label
            )));
        }
    } else if let Some(user) = current
        .iter()
        .find(|m| m.enabled && m.requires.iter().any(|r| r == module_id))
    {
        return Err(ApiError::Conflict(format!(
            "turn off {} first; it needs {}",
            user.label, module.label
        )));
    }
    sqlx::query(
        "INSERT INTO tenant_modules (tenant_id, module_id, enabled)
         VALUES (current_setting('app.tenant_id')::uuid, $1, $2)
         ON CONFLICT (tenant_id, module_id) DO UPDATE SET enabled = $2, updated_at = now()",
    )
    .bind(module_id)
    .bind(enabled)
    .execute(&mut *c)
    .await?;
    record(
        &mut *c,
        Entry {
            actor: Some(actor.user_id),
            action: if enabled {
                "module.enabled"
            } else {
                "module.disabled"
            },
            entity_type: "module",
            entity_id: None,
            request_id: Some(actor.request_id),
            metadata: serde_json::json!({ "module": module_id }),
        },
    )
    .await?;
    list_modules(c).await
}
