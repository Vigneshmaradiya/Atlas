//! HTTP layer for the company glossary (ADR 0037). Rules live in `atlas_administration::glossary`.
use crate::auth::{AppState, AuthUser, RequestId};
use crate::extract::{ApiJson, ApiPath};
use crate::system::ErrorBody;
use atlas_administration::glossary::{GlossaryHistoryItem, GlossaryInput, GlossaryVersion};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use axum::{extract::State, Extension, Json};

/// The current glossary (version 0 and an empty body when none is written). Needs `glossary.read`.
#[utoipa::path(get, path = "/glossary", operation_id = "get_glossary", security(("bearer" = [])), responses(
    (status = 200, body = GlossaryVersion), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn current(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<GlossaryVersion>, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_administration::glossary::current(&mut tx, &user.permissions).await?,
    ))
}

/// Every version, newest first, without the text. Needs `glossary.read`.
#[utoipa::path(get, path = "/glossary/versions", operation_id = "list_glossary_versions", security(("bearer" = [])), responses(
    (status = 200, body = Vec<GlossaryHistoryItem>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn history(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<GlossaryHistoryItem>>, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_administration::glossary::history(&mut tx, &user.permissions).await?,
    ))
}

/// One version with its text. Needs `glossary.read`.
#[utoipa::path(get, path = "/glossary/versions/{version}", operation_id = "get_glossary_version", security(("bearer" = [])),
    params(("version" = i32, Path, description = "Version number")), responses(
    (status = 200, body = GlossaryVersion), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn version(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(n): ApiPath<i32>,
) -> Result<Json<GlossaryVersion>, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_administration::glossary::version(&mut tx, &user.permissions, n).await?,
    ))
}

/// Saves the text as a new version. Needs `glossary.write`. 409 when `base_version` is no longer the latest.
#[utoipa::path(put, path = "/glossary", operation_id = "save_glossary", security(("bearer" = [])), request_body = GlossaryInput, responses(
    (status = 200, body = GlossaryVersion), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn save(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<GlossaryInput>,
) -> Result<Json<GlossaryVersion>, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let v = atlas_administration::glossary::save(&mut tx, &actor, &user.permissions, body).await?;
    tx.commit().await?;
    Ok(Json(v))
}
