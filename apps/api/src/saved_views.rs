//! HTTP layer for saved grid views (ADR 0026). Any signed-in user manages their own; no permission code is needed.
use crate::auth::{AppState, AuthUser, RequestId};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::system::ErrorBody;
use atlas_administration::saved_views::{SavedView, SavedViewInput};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use axum::{extract::State, http::StatusCode, Extension, Json};
use serde::Deserialize;
use uuid::Uuid;

#[derive(Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct GridParam {
    /// The list the views belong to, such as `purchase-orders`.
    grid_key: String,
}

/// The caller's own saved views for one list, by name.
#[utoipa::path(get, path = "/saved-views", operation_id = "list_saved_views", security(("bearer" = [])), params(GridParam), responses(
    (status = 200, body = Vec<SavedView>), (status = 401, body = ErrorBody)))]
pub async fn list(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<GridParam>,
) -> Result<Json<Vec<SavedView>>, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_administration::saved_views::list(&mut tx, user.user_id, &p.grid_key).await?,
    ))
}

/// Saves a view, replacing the caller's view of the same name on that list.
#[utoipa::path(put, path = "/saved-views", operation_id = "save_saved_view", security(("bearer" = [])), request_body = SavedViewInput, responses(
    (status = 200, body = SavedView), (status = 401, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn save(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<SavedViewInput>,
) -> Result<Json<SavedView>, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let v = atlas_administration::saved_views::save(&mut tx, &actor, body).await?;
    tx.commit().await?;
    Ok(Json(v))
}

/// Deletes one of the caller's views. 404 for anyone else's.
#[utoipa::path(delete, path = "/saved-views/{id}", operation_id = "delete_saved_view", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Saved view id")), responses(
    (status = 204), (status = 401, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn delete(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    atlas_administration::saved_views::delete(&mut tx, &actor, id).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
