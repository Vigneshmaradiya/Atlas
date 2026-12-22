//! HTTP layer for dashboards (ADR 0065). Rules live in `atlas_administration::dashboards`.
use crate::auth::{AppState, AuthUser, RequestId};
use crate::extract::{ApiJson, ApiPath};
use crate::system::ErrorBody;
use atlas_administration::dashboards::{Dashboard, DashboardDetail, DashboardInput, RoleOption};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use axum::{extract::State, http::StatusCode, Extension, Json};
use serde::Deserialize;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Deserialize, ToSchema)]
pub struct AddTile {
    pub report_id: Uuid,
}

/// Dashboards the caller owns or that are shared with one of their roles. Needs `report.read`.
#[utoipa::path(get, path = "/dashboards", operation_id = "list_dashboards", security(("bearer" = [])), responses(
    (status = 200, body = Vec<Dashboard>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<Dashboard>>, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_administration::dashboards::list(&mut tx, &user.permissions, user.user_id).await?,
    ))
}

/// The roles a dashboard can be shared with. Needs `report.write`.
#[utoipa::path(get, path = "/dashboards/roles", operation_id = "list_dashboard_roles", security(("bearer" = [])), responses(
    (status = 200, body = Vec<RoleOption>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn roles(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<RoleOption>>, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_administration::dashboards::roles(&mut tx, &user.permissions).await?,
    ))
}

/// The caller's Home dashboard with its tiles, or null when none is set. Needs `report.read`.
#[utoipa::path(get, path = "/dashboards/home", operation_id = "home_dashboard", security(("bearer" = [])), responses(
    (status = 200, body = Option<DashboardDetail>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn home(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Option<DashboardDetail>>, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_administration::dashboards::home(&mut tx, &user.permissions, user.user_id).await?,
    ))
}

/// One dashboard with its tiles (each tile's report definition; tiles run as the person who opens it). 404 when not visible.
#[utoipa::path(get, path = "/dashboards/{id}", operation_id = "get_dashboard", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Dashboard id")), responses(
    (status = 200, body = DashboardDetail), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<DashboardDetail>, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_administration::dashboards::get(&mut tx, &user.permissions, user.user_id, id).await?,
    ))
}

/// Creates a dashboard. Needs `report.write`. A name is unique per owner (409).
#[utoipa::path(post, path = "/dashboards", operation_id = "create_dashboard", security(("bearer" = [])), request_body = DashboardInput, responses(
    (status = 200, body = DashboardDetail), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<DashboardInput>,
) -> Result<Json<DashboardDetail>, ApiError> {
    save(s, user, rid, None, body).await
}

/// Replaces name, sharing and tiles of one of the caller's own dashboards. 404 for anyone else's.
#[utoipa::path(put, path = "/dashboards/{id}", operation_id = "update_dashboard", security(("bearer" = [])), request_body = DashboardInput,
    params(("id" = Uuid, Path, description = "Dashboard id")), responses(
    (status = 200, body = DashboardDetail), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<DashboardInput>,
) -> Result<Json<DashboardDetail>, ApiError> {
    save(s, user, rid, Some(id), body).await
}

async fn save(
    s: AppState,
    user: AuthUser,
    rid: RequestId,
    id: Option<Uuid>,
    body: DashboardInput,
) -> Result<Json<DashboardDetail>, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let d = atlas_administration::dashboards::save(&mut tx, &actor, &user.permissions, id, body)
        .await?;
    tx.commit().await?;
    Ok(Json(d))
}

/// Adds a saved report as the last tile of one of the caller's own dashboards. Needs `report.write`.
#[utoipa::path(post, path = "/dashboards/{id}/tiles", operation_id = "add_dashboard_tile", security(("bearer" = [])), request_body = AddTile,
    params(("id" = Uuid, Path, description = "Dashboard id")), responses(
    (status = 200, body = DashboardDetail), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn add_tile(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<AddTile>,
) -> Result<Json<DashboardDetail>, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    let actor = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let d = atlas_administration::dashboards::add_tile(
        &mut tx,
        &actor,
        &user.permissions,
        id,
        body.report_id,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(d))
}

/// Deletes one of the caller's own dashboards. 404 for anyone else's.
#[utoipa::path(delete, path = "/dashboards/{id}", operation_id = "delete_dashboard", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Dashboard id")), responses(
    (status = 204), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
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
    atlas_administration::dashboards::delete(&mut tx, &actor, &user.permissions, id).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Makes a dashboard the caller's Home dashboard (replacing any other). Needs `report.read`.
#[utoipa::path(put, path = "/dashboards/{id}/home", operation_id = "set_home_dashboard", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Dashboard id")), responses(
    (status = 204), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn set_home(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    pin(s, user, id, true).await
}

/// Stops showing the dashboard on the caller's Home.
#[utoipa::path(delete, path = "/dashboards/{id}/home", operation_id = "clear_home_dashboard", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Dashboard id")), responses(
    (status = 204), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn clear_home(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode, ApiError> {
    pin(s, user, id, false).await
}

async fn pin(s: AppState, user: AuthUser, id: Uuid, on: bool) -> Result<StatusCode, ApiError> {
    let mut tx = s.tenant_tx(&user).await?;
    atlas_administration::dashboards::set_home(&mut tx, &user.permissions, user.user_id, id, on)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
