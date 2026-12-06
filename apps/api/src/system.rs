use crate::auth::{AppState, AuthUser};
use atlas_errors::ApiError;
use axum::{extract::State, http::StatusCode, Json};
use serde::Serialize;
use std::time::Duration;
use utoipa::ToSchema;

#[derive(Serialize, ToSchema)]
pub struct Me {
    pub user_id: uuid::Uuid,
    pub tenant_id: uuid::Uuid,
    pub tenant_name: String,
    pub email: Option<String>,
    pub display_name: Option<String>,
    /// The caller's role names, sorted.
    pub roles: Vec<String>,
    /// What this user may do, sorted. For showing or hiding controls only: the API enforces every permission itself.
    pub permissions: Vec<String>,
    /// Ids of the business modules this organisation has on. For showing or hiding screens only.
    pub modules: Vec<String>,
}

/// The authenticated caller, their tenant and their permissions.
#[utoipa::path(get, path = "/me", security(("bearer" = [])), responses(
    (status = 200, body = Me), (status = 401, body = ErrorBody)))]
pub async fn me(State(s): State<AppState>, user: AuthUser) -> Result<Json<Me>, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    let tenant_name: String = sqlx::query_scalar("SELECT name FROM tenants WHERE id = $1")
        .bind(user.tenant_id)
        .fetch_one(&mut *tx)
        .await?;
    let me = atlas_administration::get_user(&mut tx, user.user_id).await?;
    let modules = atlas_administration::list_modules(&mut tx)
        .await?
        .into_iter()
        .filter(|m| m.enabled)
        .map(|m| m.id)
        .collect();
    let mut permissions: Vec<String> = user.permissions.iter().cloned().collect();
    permissions.sort();
    Ok(Json(Me {
        user_id: user.user_id,
        tenant_id: user.tenant_id,
        tenant_name,
        email: me.email,
        display_name: me.display_name,
        roles: me.roles,
        permissions,
        modules,
    }))
}

/// Error body shared by every non-2xx response (see `atlas_errors::ApiError`).
#[derive(Serialize, ToSchema)]
pub struct ErrorBody {
    error: ErrorDetail,
}

#[derive(Serialize, ToSchema)]
pub struct ErrorDetail {
    /// Machine-readable: validation_failed, unauthorized, forbidden, not_found, conflict, unavailable, internal.
    code: String,
    message: String,
}

/// 200 only while the database answers; otherwise 503.
#[utoipa::path(get, path = "/health", responses((status = 200, description = "Database reachable"), (status = 503, description = "Database unreachable")))]
pub async fn health(State(state): State<AppState>) -> StatusCode {
    let pool = state.pool;
    // The timeout covers a dead idle connection, which the pool's acquire timeout does not.
    let check = tokio::time::timeout(
        Duration::from_secs(3),
        sqlx::query("SELECT 1").execute(&pool),
    );
    match check.await {
        Ok(Ok(_)) => StatusCode::OK,
        _ => {
            tracing::error!("health check failed");
            StatusCode::SERVICE_UNAVAILABLE
        }
    }
}

pub async fn not_found() -> ApiError {
    ApiError::NotFound("route")
}
