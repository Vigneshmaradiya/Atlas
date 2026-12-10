//! HTTP layer for stock counts (ADR 0023). The rules live in `atlas_inventory::counts`.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_inventory::counts::{Count, CountPage, CountUpdate, ListParams, OpenCount};
use axum::{extract::State, http::StatusCode, Extension, Json};
use uuid::Uuid;

/// Stock counts, newest first, with optional search by number, `status` filter and paging. Needs `stock.read`.
#[utoipa::path(get, path = "/stock-counts", operation_id = "list_stock_counts", security(("bearer" = [])), params(ListParams), responses(
    (status = 200, body = CountPage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn list(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(params): ApiQuery<ListParams>,
) -> Result<Json<CountPage>, ApiError> {
    user.require("stock.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_inventory::counts::list(&mut tx, &params).await?))
}

/// One count with its lines. Needs `stock.read`.
#[utoipa::path(get, path = "/stock-counts/{id}", operation_id = "get_stock_count", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Count id")), responses(
    (status = 200, body = Count), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Count>, ApiError> {
    user.require("stock.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_inventory::counts::get(&mut tx, id).await?))
}

/// Opens a count of a warehouse and freezes what the books say for each product. Needs `stock.count`.
#[utoipa::path(post, path = "/stock-counts", operation_id = "open_stock_count", security(("bearer" = [])), request_body = OpenCount, responses(
    (status = 201, body = Count), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn open(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<OpenCount>,
) -> Result<(StatusCode, Json<Count>), ApiError> {
    user.authorize(&s, &rid.0, "stock.count", Scope::Tenant, "stock_count.open")
        .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let c = atlas_inventory::counts::open(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        body,
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(c)))
}

/// Writes counted quantities and removes lines while the count is open (409 otherwise). Needs `stock.count`.
#[utoipa::path(put, path = "/stock-counts/{id}", operation_id = "update_stock_count", security(("bearer" = [])), request_body = CountUpdate,
    params(("id" = Uuid, Path, description = "Count id")), responses(
    (status = 200, body = Count), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<CountUpdate>,
) -> Result<Json<Count>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "stock.count",
        Scope::Tenant,
        "stock_count.update",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let c = atlas_inventory::counts::update(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        id,
        body,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(c))
}

/// Posts the variances as adjustments. Someone other than the person who opened the count posts it (409), and every line
/// must be counted. Needs `stock.post_count`.
#[utoipa::path(post, path = "/stock-counts/{id}/post", operation_id = "post_stock_count", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Count id")), responses(
    (status = 200, body = Count), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn post_count(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Count>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "stock.post_count",
        Scope::Tenant,
        "stock_count.post",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let c = atlas_inventory::counts::post_count(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        id,
    )
    .await?;
    atlas_finance::stock_posting::post_event(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        atlas_finance::stock_posting::Event::CountAdjustment,
        id,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(c))
}

/// Cancels an open count; nothing was posted. Needs `stock.count`.
#[utoipa::path(post, path = "/stock-counts/{id}/cancel", operation_id = "cancel_stock_count", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Count id")), responses(
    (status = 200, body = Count), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn cancel(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Count>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "stock.count",
        Scope::Tenant,
        "stock_count.cancel",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let c = atlas_inventory::counts::cancel(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        id,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(c))
}
