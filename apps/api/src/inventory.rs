//! Read-only stock views. Stock only changes through domain operations such as goods receipts.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiQuery};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_inventory::{
    BalanceListParams, BalancePage, LowStock, MovementPage, MovementParams, ReorderLevel,
    SetReorderLevel,
};
use axum::{extract::State, Extension, Json};

/// Current stock per product and warehouse: search (`q`), sorting and paging. Needs `stock.read`.
#[utoipa::path(get, path = "/stock/balances", security(("bearer" = [])), params(BalanceListParams), responses(
    (status = 200, body = BalancePage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn balances(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(params): ApiQuery<BalanceListParams>,
) -> Result<Json<BalancePage>, ApiError> {
    user.require("stock.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_inventory::list_balances(&mut tx, &params).await?,
    ))
}

/// Stock history (the ledger), newest first, optionally for one product or warehouse. Needs `stock.read`.
#[utoipa::path(get, path = "/stock/movements", security(("bearer" = [])), params(MovementParams), responses(
    (status = 200, body = MovementPage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 422, body = ErrorBody)))]
pub async fn movements(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<MovementParams>,
) -> Result<Json<MovementPage>, ApiError> {
    user.require("stock.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_inventory::list_movements(&mut tx, &p).await?))
}

/// Warehouse/product pairs at or below their reorder level right now. Needs `stock.read`.
#[utoipa::path(get, path = "/stock/low", security(("bearer" = [])), responses(
    (status = 200, body = Vec<LowStock>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn low_stock(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<LowStock>>, ApiError> {
    user.require("stock.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_inventory::list_low_stock(&mut tx).await?))
}

/// All reorder levels. Needs `stock.read`.
#[utoipa::path(get, path = "/reorder-levels", security(("bearer" = [])), responses(
    (status = 200, body = Vec<ReorderLevel>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list_reorder_levels(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<ReorderLevel>>, ApiError> {
    user.require("stock.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_inventory::list_reorder_levels(&mut tx).await?))
}

/// Sets or changes the reorder level for a product in a warehouse (same call creates or updates). Needs
/// `reorder_level.write`.
#[utoipa::path(put, path = "/reorder-levels", security(("bearer" = [])), request_body = SetReorderLevel, responses(
    (status = 200, body = ReorderLevel), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 422, body = ErrorBody)))]
pub async fn set_reorder_level(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<SetReorderLevel>,
) -> Result<Json<ReorderLevel>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "reorder_level.write",
        Scope::Tenant,
        "reorder_level.set",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let level = atlas_inventory::set_reorder_level(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        body,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(level))
}
