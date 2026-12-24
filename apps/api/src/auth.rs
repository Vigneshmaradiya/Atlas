use atlas_errors::ApiError;
use atlas_identity::Verifier;
use axum::{
    extract::FromRequestParts,
    http::{header::AUTHORIZATION, request::Parts},
};
use sqlx::PgPool;
use std::sync::Arc;

/// The correlation id of the current request, for handlers that record it (audit).
#[derive(Clone)]
pub struct RequestId(pub String);

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub verifier: Arc<Verifier>,
    /// Atlas's own address as token issuer, recorded on the users this API creates.
    pub issuer: Arc<str>,
    /// Atlas's own sign-in (ADR 0021, 0051): the only way people are identified.
    pub native: Arc<NativeState>,
}

/// Everything native sign-in needs beyond the pool.
pub struct NativeState {
    pub signer: atlas_identity::native::Signer,
    pub mailer: Arc<dyn atlas_identity::native::Mailer>,
    /// The address people use for Atlas, no trailing slash: the token issuer and the base of reset links.
    pub public_url: String,
    pub secure_cookie: bool,
    pub cookie_path: String,
    /// How many proxies in front of the API append to X-Forwarded-For (0: none, so the header is not believed).
    pub trusted_proxies: usize,
    /// Organisations, sign-up and addresses (ADR 0022).
    pub org: crate::signup::OrgConfig,
}

/// The caller, from a verified bearer token. The tenant comes from the `users` row, never the token.
pub struct AuthUser {
    pub user_id: uuid::Uuid,
    pub tenant_id: uuid::Uuid,
    pub permissions: std::collections::HashSet<String>,
}

/// Where a permission is being exercised. Every grant is tenant-wide today, so holding the permission
/// covers any scope. Call sites already say which scope they mean, so company- or warehouse-scoped
/// grants can be added later by changing `allows` alone (and loading the grants with their scope).
/// Use `Company` once the company is known (e.g. after loading the order being acted on).
#[allow(dead_code)] // `Company` is not constructed by a handler yet; see the test and ADR 0005
#[derive(Debug, Clone, Copy)]
pub enum Scope {
    Tenant,
    Company(uuid::Uuid),
}

impl AuthUser {
    /// The single place that decides whether `permission` holds in `scope`.
    fn allows(&self, permission: &str, _scope: Scope) -> bool {
        self.permissions.contains(permission)
    }

    /// Like `require`, but a refusal is also written to the audit log (in its own transaction:
    /// a refused request has no change to roll back with). Used for writes; plain reads are not
    /// audited.
    pub async fn authorize(
        &self,
        state: &AppState,
        request_id: &str,
        permission: &str,
        scope: Scope,
        action: &str,
    ) -> Result<(), ApiError> {
        if self.allows(permission, scope) {
            return Ok(());
        }
        let entry = atlas_audit::Entry {
            actor: Some(self.user_id),
            action: &format!("{action}.denied"),
            entity_type: "permission",
            entity_id: None,
            request_id: Some(request_id),
            metadata: serde_json::json!({ "permission": permission }),
        };
        let logged = async {
            let mut tx = atlas_database::begin_tenant(&state.pool, self.tenant_id).await?;
            atlas_audit::record(&mut tx, entry).await?;
            tx.commit().await
        };
        if let Err(e) = logged.await {
            tracing::error!(error = %e, "could not audit denied request");
        }
        Err(ApiError::MissingPermission(permission.to_owned()))
    }

    /// Permissions are checked by Rust on every request, never delegated to the identity provider.
    pub fn require(&self, permission: &str, scope: Scope) -> Result<(), ApiError> {
        if self.allows(permission, scope) {
            Ok(())
        } else {
            Err(ApiError::MissingPermission(permission.to_owned()))
        }
    }
}

impl FromRequestParts<AppState> for AuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or(ApiError::Unauthorized)?;
        let claims = state.verifier.verify(token).await.map_err(|e| {
            tracing::warn!(error = %e, "token rejected");
            ApiError::Unauthorized
        })?;
        let user = atlas_identity::find_user(&state.pool, &claims.iss, &claims.sub)
            .await
            .map_err(ApiError::internal)?
            .ok_or_else(|| {
                tracing::warn!(sub = %claims.sub, "valid token for unknown user");
                ApiError::Unauthorized
            })?;
        if !user.active {
            tracing::warn!(user = %user.id, "deactivated user refused");
            return Err(ApiError::Forbidden);
        }
        // Per-tenant API allowance (ADR 0024); the limiter is an extension added by `hardening::layers`.
        if let Some(limiter) = parts.extensions.get::<Arc<crate::hardening::RateLimiter>>() {
            // In demo mode every visitor shares one organisation, so a per-organisation bucket would let one visitor who loops
            // use up everyone's allowance (ADR 0042): each user gets their own bucket instead.
            let key = if state.native.org.demo.on {
                user.id
            } else {
                user.tenant_id
            };
            limiter.check(key)?;
        }
        let permissions = atlas_identity::permissions(&state.pool, user.tenant_id, user.id)
            .await
            .map_err(ApiError::internal)?;
        Ok(Self {
            user_id: user.id,
            tenant_id: user.tenant_id,
            permissions,
        })
    }
}

impl AppState {
    /// Starts the caller's tenant-scoped transaction (see `atlas_database::begin_tenant`).
    pub async fn tenant_tx(
        &self,
        user: &AuthUser,
    ) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, ApiError> {
        Ok(atlas_database::begin_tenant(&self.pool, user.tenant_id).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn user(perms: &[&str]) -> AuthUser {
        AuthUser {
            user_id: Uuid::nil(),
            tenant_id: Uuid::nil(),
            permissions: perms.iter().map(|p| p.to_string()).collect(),
        }
    }

    #[test]
    fn tenant_wide_grants_cover_every_scope_and_missing_ones_none() {
        let u = user(&["stock.read"]);
        let company = Scope::Company(Uuid::new_v4());
        assert!(u.require("stock.read", Scope::Tenant).is_ok());
        assert!(u.require("stock.read", company).is_ok());
        assert!(matches!(
            u.require("stock.write", Scope::Tenant),
            Err(ApiError::MissingPermission(_))
        ));
        assert!(matches!(
            u.require("stock.write", company),
            Err(ApiError::MissingPermission(_))
        ));
    }
}
