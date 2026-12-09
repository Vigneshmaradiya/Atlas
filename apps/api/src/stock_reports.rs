//! HTTP layer for the read-only stock reports (ADR 0028). The queries live in `atlas_inventory::reports`.
use crate::auth::{AppState, AuthUser, Scope};
use crate::extract::ApiQuery;
use crate::system::ErrorBody;
use atlas_errors::ApiError;
use atlas_inventory::reports::{LedgerPage, LedgerParams, WarehouseOverview};
use axum::{extract::State, Json};

/// Ledger for one product, oldest first, with a running balance; filter by warehouse, date range and movement type. Needs `stock.read`.
#[utoipa::path(get, path = "/stock/ledger", operation_id = "stock_ledger", security(("bearer" = [])), params(LedgerParams), responses(
    (status = 200, body = LedgerPage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn ledger(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<LedgerParams>,
) -> Result<Json<LedgerPage>, ApiError> {
    user.require("stock.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_inventory::reports::ledger(&mut tx, &p).await?))
}

/// On hand, reserved, available and products below reorder level, per active warehouse. Needs `stock.read`.
#[utoipa::path(get, path = "/stock/overview", operation_id = "stock_overview", security(("bearer" = [])), responses(
    (status = 200, body = Vec<WarehouseOverview>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn overview(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<WarehouseOverview>>, ApiError> {
    user.require("stock.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_inventory::reports::overview(&mut tx).await?))
}
