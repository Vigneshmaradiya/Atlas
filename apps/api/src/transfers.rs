//! HTTP layer for stock transfers (ADR 0022). The rules live in `atlas_inventory::transfers`.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_inventory::transfers::{ListParams, Transfer, TransferInput, TransferPage};
use axum::{extract::State, http::StatusCode, Extension, Json};
use uuid::Uuid;

/// Stock transfers, newest first, with optional search by number and paging. Needs `stock.read`.
#[utoipa::path(get, path = "/stock-transfers", operation_id = "list_stock_transfers", security(("bearer" = [])), params(ListParams), responses(
    (status = 200, body = TransferPage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn list(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(params): ApiQuery<ListParams>,
) -> Result<Json<TransferPage>, ApiError> {
    user.require("stock.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_inventory::transfers::list(&mut tx, &params).await?,
    ))
}

/// One transfer with its lines. Needs `stock.read`.
#[utoipa::path(get, path = "/stock-transfers/{id}", operation_id = "get_stock_transfer", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Transfer id")), responses(
    (status = 200, body = Transfer), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Transfer>, ApiError> {
    user.require("stock.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_inventory::transfers::get(&mut tx, id).await?))
}

/// Posts a transfer between two warehouses of one company: stock leaves one and arrives in the other in one step.
/// 409 when the source does not hold enough; nothing is posted then. Needs `stock.transfer`.
#[utoipa::path(post, path = "/stock-transfers", operation_id = "create_stock_transfer", security(("bearer" = [])), request_body = TransferInput, responses(
    (status = 201, body = Transfer), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<TransferInput>,
) -> Result<(StatusCode, Json<Transfer>), ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "stock.transfer",
        Scope::Tenant,
        "stock_transfer.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let t = atlas_inventory::transfers::create(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        body,
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(t)))
}
