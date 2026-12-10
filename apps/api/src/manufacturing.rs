//! HTTP layer for Manufacturing (ADR 0036). The rules live in `atlas_manufacturing`. No compliance claim.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_manufacturing::{
    Bom, BomFilter, BomHeader, BomInput, CompleteInput, ProductionOrderDetail,
    ProductionOrderInput, ProductionOrderListParams, ProductionOrderPage, ShortageParams,
    ShortageRow,
};
use axum::{extract::State, http::StatusCode, Extension, Json};
use serde::Deserialize;
use utoipa::ToSchema;
use uuid::Uuid;

fn actor<'a>(user: &AuthUser, rid: &'a RequestId) -> Actor<'a> {
    Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    }
}

#[derive(Debug, Default, Deserialize, ToSchema)]
pub struct ReverseBody {
    /// Up to 200 characters.
    pub reason: Option<String>,
}

/// Bills of materials, newest version first per product. Needs `bom.read`.
#[utoipa::path(get, path = "/boms", operation_id = "list_boms", security(("bearer" = [])), params(BomFilter), responses(
    (status = 200, body = Vec<BomHeader>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list_boms(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(f): ApiQuery<BomFilter>,
) -> Result<Json<Vec<BomHeader>>, ApiError> {
    user.require("bom.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_manufacturing::list_boms(&mut tx, &f).await?))
}

/// One BOM with its lines. Needs `bom.read`.
#[utoipa::path(get, path = "/boms/{id}", operation_id = "get_bom", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "BOM id")), responses(
    (status = 200, body = Bom), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get_bom(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Bom>, ApiError> {
    user.require("bom.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_manufacturing::get_bom(&mut tx, id).await?))
}

/// Adds the next BOM version of a product; earlier versions stay. Needs `bom.write`.
#[utoipa::path(post, path = "/boms", operation_id = "create_bom", security(("bearer" = [])), request_body = BomInput, responses(
    (status = 201, body = Bom), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_bom(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<BomInput>,
) -> Result<(StatusCode, Json<Bom>), ApiError> {
    user.authorize(&s, &rid.0, "bom.write", Scope::Tenant, "bom.create")
        .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let b = atlas_manufacturing::create_bom(&mut tx, &actor(&user, &rid), body).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(b)))
}

/// Production orders, newest first, with search (number or SKU), `status` filter and paging. Needs `production_order.read`.
#[utoipa::path(get, path = "/production-orders", operation_id = "list_production_orders", security(("bearer" = [])), params(ProductionOrderListParams), responses(
    (status = 200, body = ProductionOrderPage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn list_orders(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<ProductionOrderListParams>,
) -> Result<Json<ProductionOrderPage>, ApiError> {
    user.require("production_order.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_manufacturing::list_orders(&mut tx, &p).await?))
}

/// One production order with its components and completions. Needs `production_order.read`.
#[utoipa::path(get, path = "/production-orders/{id}", operation_id = "get_production_order", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Production order id")), responses(
    (status = 200, body = ProductionOrderDetail), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get_order(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<ProductionOrderDetail>, ApiError> {
    user.require("production_order.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_manufacturing::order_detail(&mut tx, id).await?))
}

/// Creates a draft order from the product's BOM (current version unless `bom_id` is given). Needs `production_order.write`.
#[utoipa::path(post, path = "/production-orders", operation_id = "create_production_order", security(("bearer" = [])), request_body = ProductionOrderInput, responses(
    (status = 201, body = ProductionOrderDetail), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_order(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<ProductionOrderInput>,
) -> Result<(StatusCode, Json<ProductionOrderDetail>), ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "production_order.write",
        Scope::Tenant,
        "production_order.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let o = atlas_manufacturing::create_order(&mut tx, &actor(&user, &rid), body).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(o)))
}

/// draft -> released: reserves every component. 409 when a component is not available (nothing is reserved). Needs `production_order.release`.
#[utoipa::path(post, path = "/production-orders/{id}/release", operation_id = "release_production_order", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Production order id")), responses(
    (status = 200, body = ProductionOrderDetail), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn release_order(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<ProductionOrderDetail>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "production_order.release",
        Scope::Tenant,
        "production_order.release",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let o = atlas_manufacturing::release_order(&mut tx, &actor(&user, &rid), id).await?;
    tx.commit().await?;
    Ok(Json(o))
}

/// draft or released -> cancelled; reservations are released. Needs `production_order.write`.
#[utoipa::path(post, path = "/production-orders/{id}/cancel", operation_id = "cancel_production_order", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Production order id")), responses(
    (status = 200, body = ProductionOrderDetail), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn cancel_order(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<ProductionOrderDetail>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "production_order.write",
        Scope::Tenant,
        "production_order.cancel",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let o = atlas_manufacturing::cancel_order(&mut tx, &actor(&user, &rid), id).await?;
    tx.commit().await?;
    Ok(Json(o))
}

/// Reports a (partial) completion: consumes components and receives the finished product in one transaction. 409 on missing stock or too large a quantity. Needs `production_order.complete`.
#[utoipa::path(post, path = "/production-orders/{id}/complete", operation_id = "complete_production_order", security(("bearer" = [])), request_body = CompleteInput,
    params(("id" = Uuid, Path, description = "Production order id")), responses(
    (status = 200, body = ProductionOrderDetail), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn complete_order(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<CompleteInput>,
) -> Result<Json<ProductionOrderDetail>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "production_order.complete",
        Scope::Tenant,
        "production_order.complete",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let o = atlas_manufacturing::complete_order(&mut tx, &actor(&user, &rid), id, body).await?;
    // The completion just made is the one with the highest sequence number (ADR 0041).
    if let Some(done) = o.completions.iter().max_by_key(|c| c.seq) {
        atlas_finance::stock_posting::post_event(
            &mut tx,
            &actor(&user, &rid),
            atlas_finance::stock_posting::Event::Completion,
            done.id,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Json(o))
}

/// Reverses one completion with opposite stock movements. 409 when already reversed or the finished product is gone. Needs `production_order.complete`.
#[utoipa::path(post, path = "/production-orders/{id}/completions/{completion_id}/reverse", operation_id = "reverse_production_completion", security(("bearer" = [])), request_body = ReverseBody,
    params(("id" = Uuid, Path, description = "Production order id"), ("completion_id" = Uuid, Path, description = "Completion id")), responses(
    (status = 200, body = ProductionOrderDetail), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn reverse_completion(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath((id, completion_id)): ApiPath<(Uuid, Uuid)>,
    ApiJson(body): ApiJson<ReverseBody>,
) -> Result<Json<ProductionOrderDetail>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "production_order.complete",
        Scope::Tenant,
        "production_order.reverse",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let o = atlas_manufacturing::reverse_completion(
        &mut tx,
        &actor(&user, &rid),
        id,
        completion_id,
        body.reason,
    )
    .await?;
    atlas_finance::stock_posting::post_event(
        &mut tx,
        &actor(&user, &rid),
        atlas_finance::stock_posting::Event::CompletionReversal,
        completion_id,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(o))
}

/// Components of open orders not covered by free stock. Needs `production_order.read`.
#[utoipa::path(get, path = "/production-shortages", operation_id = "list_production_shortages", security(("bearer" = [])), params(ShortageParams), responses(
    (status = 200, body = Vec<ShortageRow>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn shortages(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<ShortageParams>,
) -> Result<Json<Vec<ShortageRow>>, ApiError> {
    user.require("production_order.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_manufacturing::shortages(&mut tx, &p).await?))
}
