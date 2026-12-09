//! HTTP layer for stock reservations and issues (ADR 0025). The rules live in `atlas_inventory::reservations`.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_inventory::reservations::{ListParams, Reservation, ReservationInput, ReservationPage};
use axum::{extract::State, http::StatusCode, Extension, Json};
use uuid::Uuid;

/// Stock reservations, newest first, with optional search (number, reference or SKU), `status` filter and paging. Needs `stock.read`.
#[utoipa::path(get, path = "/stock-reservations", operation_id = "list_stock_reservations", security(("bearer" = [])), params(ListParams), responses(
    (status = 200, body = ReservationPage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn list(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(params): ApiQuery<ListParams>,
) -> Result<Json<ReservationPage>, ApiError> {
    user.require("stock.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_inventory::reservations::list(&mut tx, &params).await?,
    ))
}

/// One reservation. Needs `stock.read`.
#[utoipa::path(get, path = "/stock-reservations/{id}", operation_id = "get_stock_reservation", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Reservation id")), responses(
    (status = 200, body = Reservation), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Reservation>, ApiError> {
    user.require("stock.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_inventory::reservations::get(&mut tx, id).await?))
}

/// Sets stock aside. 409 when the quantity is more than is available (on hand minus other active reservations). Needs `stock.reserve`.
#[utoipa::path(post, path = "/stock-reservations", operation_id = "create_stock_reservation", security(("bearer" = [])), request_body = ReservationInput, responses(
    (status = 201, body = Reservation), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<ReservationInput>,
) -> Result<(StatusCode, Json<Reservation>), ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "stock.reserve",
        Scope::Tenant,
        "stock_reservation.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let r = atlas_inventory::reservations::create(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        body,
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(r)))
}

/// Releases an active reservation; nothing was posted. Needs `stock.reserve`.
#[utoipa::path(post, path = "/stock-reservations/{id}/release", operation_id = "release_stock_reservation", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Reservation id")), responses(
    (status = 200, body = Reservation), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn release(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Reservation>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "stock.reserve",
        Scope::Tenant,
        "stock_reservation.release",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let r = atlas_inventory::reservations::release(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        id,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(r))
}

/// Issues the reserved stock out of the warehouse and closes the reservation, all or nothing (409 when it cannot be covered). Needs `stock.issue`.
#[utoipa::path(post, path = "/stock-reservations/{id}/fulfil", operation_id = "fulfil_stock_reservation", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Reservation id")), responses(
    (status = 200, body = Reservation), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn fulfil(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Reservation>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "stock.issue",
        Scope::Tenant,
        "stock_reservation.fulfil",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let r = atlas_inventory::reservations::fulfil(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        id,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(r))
}
