//! HTTP layer for switching business modules on and off (ADR 0016). Needs `module.write`.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath};
use crate::system::ErrorBody;
use atlas_administration::ModuleRow;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use axum::{extract::State, Extension, Json};
use serde::Deserialize;
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
pub struct ModuleInput {
    pub enabled: bool,
}

/// Every business module and whether this organisation has it on. Needs `module.write`.
#[utoipa::path(get, path = "/modules", operation_id = "list_modules", security(("bearer" = [])), responses(
    (status = 200, body = Vec<ModuleRow>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<ModuleRow>>, ApiError> {
    user.require("module.write", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_administration::list_modules(&mut tx).await?))
}

/// Switches a module on or off for the whole organisation. Switching one off removes its permissions from every user
/// at once; data is kept. 409 for a core module or a broken dependency, 404 for an unknown module. Needs `module.write`.
#[utoipa::path(put, path = "/modules/{id}", operation_id = "set_module", security(("bearer" = [])), request_body = ModuleInput,
    params(("id" = String, Path, description = "Module id")), responses(
    (status = 200, body = Vec<ModuleRow>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn set(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<String>,
    ApiJson(body): ApiJson<ModuleInput>,
) -> Result<Json<Vec<ModuleRow>>, ApiError> {
    user.authorize(&s, &rid.0, "module.write", Scope::Tenant, "module.set")
        .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let out = atlas_administration::set_module(&mut tx, &actor, &id, body.enabled).await?;
    tx.commit().await?;
    Ok(Json(out))
}
