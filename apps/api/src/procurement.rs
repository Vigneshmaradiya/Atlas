//! HTTP layer for purchase orders: authenticate, check permission, open the tenant transaction,
//! call `atlas_procurement`, commit. Approving needs its own permission (`purchase_order.approve`).
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::idempotency::{Begin, IdemJson};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_procurement::{
    GoodsReceipt, ListParams, PurchaseOrder, PurchaseOrderInput, ReceiptInput, Received,
    StatusCount, SummaryPage,
};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    Extension, Json,
};
use uuid::Uuid;

/// Purchase orders of the caller's tenant, newest first, with optional search (`q`: number or
/// supplier name), `status` filter and paging. Needs `purchase_order.read`.
#[utoipa::path(get, path = "/purchase-orders", security(("bearer" = [])), params(ListParams), responses(
    (status = 200, body = SummaryPage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 422, body = ErrorBody)))]
pub async fn list(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(params): ApiQuery<ListParams>,
) -> Result<Json<SummaryPage>, ApiError> {
    user.require("purchase_order.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_procurement::list(&mut tx, &params).await?))
}

/// Orders per status for the search text `q`, for the status tabs on the list. Needs `purchase_order.read`.
#[utoipa::path(get, path = "/purchase-orders/counts", operation_id = "purchase_order_counts", security(("bearer" = [])),
    params(CountParams), responses((status = 200, body = Vec<StatusCount>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn counts(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(params): ApiQuery<CountParams>,
) -> Result<Json<Vec<StatusCount>>, ApiError> {
    user.require("purchase_order.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_procurement::status_counts(&mut tx, params.q.as_deref()).await?,
    ))
}

/// Search text for `counts`.
#[derive(Debug, Default, serde::Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct CountParams {
    pub q: Option<String>,
}

/// One purchase order with its lines and total. Needs `purchase_order.read`.
#[utoipa::path(get, path = "/purchase-orders/{id}", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Purchase order id")),
    responses((status = 200, body = PurchaseOrder), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody)))]
pub async fn get(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<PurchaseOrder>, ApiError> {
    user.require("purchase_order.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_procurement::get(&mut tx, id).await?))
}

/// Creates a draft purchase order and numbers it (`PO-000001`). Needs `purchase_order.write`.
#[utoipa::path(post, path = "/purchase-orders", security(("bearer" = [])), params(("Idempotency-Key" = Option<String>, Header, description = "Optional, 1-64 characters: letters, digits, _ . : -. Repeating the same request with the same key within 24 hours returns the first response; a different body with the same key is 422")), request_body = PurchaseOrderInput, responses(
    (status = 201, body = PurchaseOrder), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 422, body = ErrorBody)))]
pub async fn create(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    IdemJson(body, idem): IdemJson<PurchaseOrderInput>,
) -> Result<axum::response::Response, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "purchase_order.write",
        Scope::Tenant,
        "purchase_order.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let idem = match idem.begin(&mut tx).await? {
        Begin::Run(i) => i,
        Begin::Replay(r) => return Ok(r),
    };
    let po = atlas_procurement::create(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        body,
    )
    .await?;
    let res = idem.finish(&mut tx, StatusCode::CREATED, &po).await?;
    tx.commit().await?;
    Ok(res)
}

/// Replaces a draft's content and lines. Other statuses are refused (409). Needs `purchase_order.write`.
#[utoipa::path(put, path = "/purchase-orders/{id}", security(("bearer" = [])), request_body = PurchaseOrderInput,
    params(("id" = Uuid, Path, description = "Purchase order id")),
    responses((status = 200, body = PurchaseOrder), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<PurchaseOrderInput>,
) -> Result<Json<PurchaseOrder>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "purchase_order.write",
        Scope::Tenant,
        "purchase_order.update",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let po = atlas_procurement::update_draft(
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
    Ok(Json(po))
}

/// draft -> approved. Needs `purchase_order.approve`.
#[utoipa::path(post, path = "/purchase-orders/{id}/approve", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Purchase order id")),
    responses((status = 200, body = PurchaseOrder), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn approve(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<PurchaseOrder>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "purchase_order.approve",
        Scope::Tenant,
        "purchase_order.approve",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let po = atlas_procurement::approve(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        id,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(po))
}

/// draft or approved (nothing received) -> cancelled. Needs `purchase_order.write`.
#[utoipa::path(post, path = "/purchase-orders/{id}/cancel", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Purchase order id")),
    responses((status = 200, body = PurchaseOrder), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn cancel(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<PurchaseOrder>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "purchase_order.write",
        Scope::Tenant,
        "purchase_order.cancel",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let po = atlas_procurement::cancel(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        id,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(po))
}

/// Receipts of one purchase order, newest first. Needs `purchase_order.read`.
#[utoipa::path(get, path = "/purchase-orders/{id}/receipts", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Purchase order id")),
    responses((status = 200, body = Vec<GoodsReceipt>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody)))]
pub async fn list_receipts(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Vec<GoodsReceipt>>, ApiError> {
    user.require("purchase_order.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_procurement::list_receipts(&mut tx, id).await?))
}

/// Receives goods against an approved or partially received order: creates the receipt, adds stock,
/// and advances the order, all in one transaction. Needs `goods_receipt.write` and an
/// `Idempotency-Key` header: repeating the same request with the same key returns the original
/// receipt (200) and adds no stock; the same key with a different body is a 409.
#[utoipa::path(post, path = "/purchase-orders/{id}/receipts", security(("bearer" = [])), request_body = ReceiptInput,
    params(("id" = Uuid, Path, description = "Purchase order id"),
           ("Idempotency-Key" = String, Header, description = "1-64 characters: letters, digits, _ . : -")),
    responses((status = 201, body = GoodsReceipt, description = "Created"),
    (status = 200, body = GoodsReceipt, description = "The same request was already done; the original receipt"),
    (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn receive(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<ReceiptInput>,
) -> Result<(StatusCode, Json<GoodsReceipt>), ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "goods_receipt.write",
        Scope::Tenant,
        "goods_receipt.create",
    )
    .await?;
    let key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| ApiError::Validation("the Idempotency-Key header is required".into()))?;
    let mut tx = s.tenant_tx(&user).await?;
    let out = atlas_procurement::receive(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        id,
        key,
        body,
    )
    .await?;
    if let Received::Created(r) = &out {
        // Stock first, then its journal entry, in the same transaction (ADR 0018; nothing posts without a rule).
        atlas_finance::stock_posting::post_event(
            &mut tx,
            &Actor {
                user_id: user.user_id,
                request_id: &rid.0,
            },
            atlas_finance::stock_posting::Event::GoodsReceipt,
            r.header.id,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(match out {
        Received::Created(r) => (StatusCode::CREATED, Json(r)),
        Received::Replayed(r) => (StatusCode::OK, Json(r)),
    })
}

/// Why a goods receipt is being reversed.
#[derive(Debug, serde::Deserialize, utoipa::ToSchema)]
pub struct ReverseInput {
    /// 1-500 characters, kept with the reversal for the audit trail.
    pub reason: String,
}

/// Reverses a whole goods receipt: counter-movements take its stock back out (the original movements
/// stay in the ledger), and the order's received quantities and status go back. 409 if the stock has
/// already left the warehouse or the receipt was already reversed. Needs `goods_receipt.reverse` and an
/// `Idempotency-Key` header, which works like it does when receiving.
#[utoipa::path(post, path = "/goods-receipts/{id}/reverse", security(("bearer" = [])), request_body = ReverseInput,
    params(("id" = Uuid, Path, description = "Goods receipt id"),
           ("Idempotency-Key" = String, Header, description = "1-64 characters: letters, digits, _ . : -")),
    responses((status = 201, body = GoodsReceipt, description = "Reversed"),
    (status = 200, body = GoodsReceipt, description = "The same request was already done"),
    (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn reverse_receipt(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    headers: HeaderMap,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<ReverseInput>,
) -> Result<(StatusCode, Json<GoodsReceipt>), ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "goods_receipt.reverse",
        Scope::Tenant,
        "goods_receipt.reverse",
    )
    .await?;
    let key = headers
        .get("idempotency-key")
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| ApiError::Validation("the Idempotency-Key header is required".into()))?;
    let mut tx = s.tenant_tx(&user).await?;
    let out = atlas_procurement::reverse(
        &mut tx,
        &Actor {
            user_id: user.user_id,
            request_id: &rid.0,
        },
        id,
        key,
        &body.reason,
    )
    .await?;
    if let Received::Created(_) = &out {
        atlas_finance::stock_posting::post_event(
            &mut tx,
            &Actor {
                user_id: user.user_id,
                request_id: &rid.0,
            },
            atlas_finance::stock_posting::Event::GoodsReceiptReversal,
            id,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(match out {
        Received::Created(r) => (StatusCode::CREATED, Json(r)),
        Received::Replayed(r) => (StatusCode::OK, Json(r)),
    })
}
