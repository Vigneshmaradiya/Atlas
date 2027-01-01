use sqlx::PgPool;
use uuid::Uuid;

/// An Atlas user, resolved from a verified token's `(issuer, subject)`.
#[derive(Debug, PartialEq, sqlx::FromRow)]
pub struct User {
    pub id: Uuid,
    pub tenant_id: Uuid,
    /// A deactivated user still resolves (so the caller can say "disabled") but must be refused.
    pub active: bool,
}

/// Looks the user up by identity-provider issuer and subject. The tenant is read from this row,
/// never from the token. This runs before any tenant is known, so it must use the owner
/// connection (`pool`), not `begin_tenant`; it is the only query that does, and it is keyed on a
/// unique `(issuer, subject)`. A throw-away demo user past `expires_at` is not found at all, so the caller answers the
/// ordinary 401 (ADR 0042).
pub async fn find_user(
    pool: &PgPool,
    issuer: &str,
    subject: &str,
) -> Result<Option<User>, sqlx::Error> {
    sqlx::query_as("SELECT id, tenant_id, active FROM users WHERE issuer = $1 AND subject = $2 AND (expires_at IS NULL OR expires_at > now()) AND tenant_id NOT IN (SELECT id FROM tenants WHERE deleted_at IS NOT NULL)")
        .bind(issuer)
        .bind(subject)
        .fetch_optional(pool)
        .await
}

/// The permission codes a user holds through their roles. Runs inside the tenant's own
/// transaction, so row-level security applies to the role tables as well.
pub async fn permissions(
    pool: &PgPool,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<std::collections::HashSet<String>, sqlx::Error> {
    let mut tx = atlas_database::begin_tenant(pool, tenant_id).await?;
    let codes: Vec<String> = sqlx::query_scalar(
        "SELECT rp.permission_code FROM user_roles ur
         JOIN role_permissions rp ON rp.role_id = ur.role_id
         WHERE ur.user_id = $1",
    )
    .bind(user_id)
    .fetch_all(&mut *tx)
    .await?;
    // A module the organisation has switched off takes its permissions away, so every handler check refuses it.
    let off: Vec<String> =
        sqlx::query_scalar("SELECT module_id FROM tenant_modules WHERE NOT enabled")
            .fetch_all(&mut *tx)
            .await?;
    Ok(codes
        .into_iter()
        .filter(|c| !crate::modules::is_switched_off(c, &off))
        .collect())
}
