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
}

/// The caller, from a verified bearer token. The tenant comes from the `users` row, never the token.
pub struct AuthUser {
    pub user_id: uuid::Uuid,
    pub tenant_id: uuid::Uuid,
    pub permissions: std::collections::HashSet<String>,
}

impl AuthUser {
    /// Like `require`, but a refusal is also written to the audit log (in its own transaction:
    /// a refused request has no change to roll back with). Used for writes; plain reads are not
    /// audited.
    pub async fn authorize(
        &self,
        state: &AppState,
        request_id: &str,
        permission: &str,
        action: &str,
    ) -> Result<(), ApiError> {
        if self.permissions.contains(permission) {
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
        Err(ApiError::Forbidden)
    }

    /// Permissions are checked by Rust on every request, never delegated to the identity provider.
    pub fn require(&self, permission: &str) -> Result<(), ApiError> {
        if self.permissions.contains(permission) {
            Ok(())
        } else {
            Err(ApiError::Forbidden)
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
