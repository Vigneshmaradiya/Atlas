//! Read-only stock views. Stock only changes through domain operations such as goods receipts.
use crate::auth::{AppState, AuthUser, Scope};
use crate::extract::ApiQuery;
use crate::system::ErrorBody;
use atlas_errors::ApiError;
use atlas_inventory::{Balance, MovementPage, MovementParams};
use axum::{extract::State, Json};

/// Current stock per product and warehouse. Needs `stock.read`.
#[utoipa::path(get, path = "/stock/balances", security(("bearer" = [])), responses(
    (status = 200, body = Vec<Balance>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn balances(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<Balance>>, ApiError> {
    user.require("stock.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_inventory::list_balances(&mut tx).await?))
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
