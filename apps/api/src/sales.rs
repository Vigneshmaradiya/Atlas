//! HTTP layer for the sales foundation (ADR 0032): quotations, sales orders, deliveries. The rules live in `atlas_sales`.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::idempotency::{Begin, IdemJson};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_sales::deliveries::{DeliveryInput, DeliveryPage, DeliveryReverseInput, SalesDelivery};
use atlas_sales::orders::{ConfirmInput, Order, OrderInput, OrderPage};
use atlas_sales::quotations::{Quotation, QuotationInput, QuotationPage};
use atlas_sales::ListParams;
use axum::{extract::State, http::StatusCode, Extension, Json};
use uuid::Uuid;

fn actor<'a>(user: &AuthUser, rid: &'a RequestId) -> Actor<'a> {
    Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    }
}

// ---- Quotations ------------------------------------------------------------------------------

/// Quotations, newest first, with search (number or customer), `status` filter and paging. Needs `quotation.read`.
#[utoipa::path(get, path = "/quotations", operation_id = "list_quotations", security(("bearer" = [])), params(ListParams), responses(
    (status = 200, body = QuotationPage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn list_quotations(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(params): ApiQuery<ListParams>,
) -> Result<Json<QuotationPage>, ApiError> {
    user.require("quotation.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_sales::quotations::list(&mut tx, &params).await?))
}

/// One quotation with its lines. Needs `quotation.read`.
#[utoipa::path(get, path = "/quotations/{id}", operation_id = "get_quotation", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Quotation id")), responses(
    (status = 200, body = Quotation), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get_quotation(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Quotation>, ApiError> {
    user.require("quotation.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_sales::quotations::get(&mut tx, id).await?))
}

/// Creates a draft quotation. Needs `quotation.write`.
#[utoipa::path(post, path = "/quotations", operation_id = "create_quotation", security(("bearer" = [])), params(("Idempotency-Key" = Option<String>, Header, description = "Optional, 1-64 characters: letters, digits, _ . : -. Repeating the same request with the same key within 24 hours returns the first response; a different body with the same key is 422")), request_body = QuotationInput, responses(
    (status = 201, body = Quotation), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_quotation(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    IdemJson(body, idem): IdemJson<QuotationInput>,
) -> Result<axum::response::Response, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "quotation.write",
        Scope::Tenant,
        "quotation.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let idem = match idem.begin(&mut tx).await? {
        Begin::Run(i) => i,
        Begin::Replay(r) => return Ok(r),
    };
    let q = atlas_sales::quotations::create(&mut tx, &actor(&user, &rid), body).await?;
    let res = idem.finish(&mut tx, StatusCode::CREATED, &q).await?;
    tx.commit().await?;
    Ok(res)
}

/// Replaces a draft quotation's header and lines. 409 once it is sent. Needs `quotation.write`.
#[utoipa::path(put, path = "/quotations/{id}", operation_id = "update_quotation", security(("bearer" = [])), request_body = QuotationInput,
    params(("id" = Uuid, Path, description = "Quotation id")), responses(
    (status = 200, body = Quotation), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update_quotation(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<QuotationInput>,
) -> Result<Json<Quotation>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "quotation.write",
        Scope::Tenant,
        "quotation.update",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let q = atlas_sales::quotations::update_draft(&mut tx, &actor(&user, &rid), id, body).await?;
    tx.commit().await?;
    Ok(Json(q))
}

macro_rules! quotation_step {
    ($name:ident, $op:literal, $path:literal, $doc:literal, $action:literal) => {
        #[doc = $doc]
        #[utoipa::path(post, path = $path, operation_id = $op, security(("bearer" = [])),
            params(("id" = Uuid, Path, description = "Quotation id")), responses(
            (status = 200, body = Quotation), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
            (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
        pub async fn $name(
            State(s): State<AppState>,
            user: AuthUser,
            Extension(rid): Extension<RequestId>,
            ApiPath(id): ApiPath<Uuid>,
        ) -> Result<Json<Quotation>, ApiError> {
            user.authorize(&s, &rid.0, "quotation.write", Scope::Tenant, $action).await?;
            let mut tx = s.tenant_tx(&user).await?;
            let q = atlas_sales::quotations::$name(&mut tx, &actor(&user, &rid), id).await?;
            tx.commit().await?;
            Ok(Json(q))
        }
    };
}
quotation_step!(
    send,
    "send_quotation",
    "/quotations/{id}/send",
    "draft -> sent. Needs `quotation.write`.",
    "quotation.send"
);
quotation_step!(
    accept,
    "accept_quotation",
    "/quotations/{id}/accept",
    "sent -> accepted. 409 when past its valid-until date. Needs `quotation.write`.",
    "quotation.accept"
);
quotation_step!(
    reject,
    "reject_quotation",
    "/quotations/{id}/reject",
    "sent -> rejected. Needs `quotation.write`.",
    "quotation.reject"
);
quotation_step!(
    expire,
    "expire_quotation",
    "/quotations/{id}/expire",
    "sent -> expired. Needs `quotation.write`.",
    "quotation.expire"
);

/// Makes a draft sales order from an accepted quotation (one per quotation). Needs `sales_order.write`.
#[utoipa::path(post, path = "/quotations/{id}/sales-order", operation_id = "create_sales_order_from_quotation", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Quotation id")), responses(
    (status = 201, body = Order), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn quotation_to_order(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<(StatusCode, Json<Order>), ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "sales_order.write",
        Scope::Tenant,
        "sales_order.from_quotation",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let o = atlas_sales::orders::from_quotation(&mut tx, &actor(&user, &rid), id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(o)))
}

// ---- Sales orders ----------------------------------------------------------------------------

/// Sales orders, newest first, with search (number or customer), `status` filter and paging. Needs `sales_order.read`.
#[utoipa::path(get, path = "/sales-orders", operation_id = "list_sales_orders", security(("bearer" = [])), params(ListParams), responses(
    (status = 200, body = OrderPage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn list_orders(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(params): ApiQuery<ListParams>,
) -> Result<Json<OrderPage>, ApiError> {
    user.require("sales_order.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_sales::orders::list(&mut tx, &params).await?))
}

/// One sales order with its lines and delivered quantities. Needs `sales_order.read`.
#[utoipa::path(get, path = "/sales-orders/{id}", operation_id = "get_sales_order", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Sales order id")), responses(
    (status = 200, body = Order), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get_order(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Order>, ApiError> {
    user.require("sales_order.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_sales::orders::get(&mut tx, id).await?))
}

/// Creates a draft sales order directly. Needs `sales_order.write`.
#[utoipa::path(post, path = "/sales-orders", operation_id = "create_sales_order", security(("bearer" = [])), params(("Idempotency-Key" = Option<String>, Header, description = "Optional, 1-64 characters: letters, digits, _ . : -. Repeating the same request with the same key within 24 hours returns the first response; a different body with the same key is 422")), request_body = OrderInput, responses(
    (status = 201, body = Order), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_order(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    IdemJson(body, idem): IdemJson<OrderInput>,
) -> Result<axum::response::Response, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "sales_order.write",
        Scope::Tenant,
        "sales_order.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let idem = match idem.begin(&mut tx).await? {
        Begin::Run(i) => i,
        Begin::Replay(r) => return Ok(r),
    };
    let o = atlas_sales::orders::create(&mut tx, &actor(&user, &rid), body).await?;
    let res = idem.finish(&mut tx, StatusCode::CREATED, &o).await?;
    tx.commit().await?;
    Ok(res)
}

/// Replaces a draft order's header and lines. 409 once it is confirmed. Needs `sales_order.write`.
#[utoipa::path(put, path = "/sales-orders/{id}", operation_id = "update_sales_order", security(("bearer" = [])), request_body = OrderInput,
    params(("id" = Uuid, Path, description = "Sales order id")), responses(
    (status = 200, body = Order), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn update_order(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<OrderInput>,
) -> Result<Json<Order>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "sales_order.write",
        Scope::Tenant,
        "sales_order.update",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let o = atlas_sales::orders::update_draft(&mut tx, &actor(&user, &rid), id, body).await?;
    tx.commit().await?;
    Ok(Json(o))
}

/// Confirms a draft order. 409 when it would take the customer over their credit limit; send `override_reason` to
/// confirm anyway (needs `sales_order.credit_override`). Reserves stock when the order asked for it. Needs `sales_order.confirm`.
#[utoipa::path(post, path = "/sales-orders/{id}/confirm", operation_id = "confirm_sales_order", security(("bearer" = [])), request_body = ConfirmInput,
    params(("id" = Uuid, Path, description = "Sales order id")), responses(
    (status = 200, body = Order), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn confirm_order(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<ConfirmInput>,
) -> Result<Json<Order>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "sales_order.confirm",
        Scope::Tenant,
        "sales_order.confirm",
    )
    .await?;
    if body
        .override_reason
        .as_deref()
        .is_some_and(|r| !r.trim().is_empty())
    {
        user.authorize(
            &s,
            &rid.0,
            "sales_order.credit_override",
            Scope::Tenant,
            "sales_order.credit_override",
        )
        .await?;
    }
    let mut tx = s.tenant_tx(&user).await?;
    let o = atlas_sales::orders::confirm(&mut tx, &actor(&user, &rid), id, body).await?;
    tx.commit().await?;
    Ok(Json(o))
}

/// Cancels a draft or confirmed order (nothing delivered) and releases its reservations. Needs `sales_order.write`.
#[utoipa::path(post, path = "/sales-orders/{id}/cancel", operation_id = "cancel_sales_order", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Sales order id")), responses(
    (status = 200, body = Order), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn cancel_order(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Order>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "sales_order.write",
        Scope::Tenant,
        "sales_order.cancel",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let o = atlas_sales::orders::cancel(&mut tx, &actor(&user, &rid), id).await?;
    tx.commit().await?;
    Ok(Json(o))
}

// ---- Deliveries ------------------------------------------------------------------------------

/// Deliveries, newest first, with search (delivery or order number, customer) and paging. Needs `delivery.read`.
#[utoipa::path(get, path = "/deliveries", operation_id = "list_deliveries", security(("bearer" = [])), params(ListParams), responses(
    (status = 200, body = DeliveryPage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn list_deliveries(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(params): ApiQuery<ListParams>,
) -> Result<Json<DeliveryPage>, ApiError> {
    user.require("delivery.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_sales::deliveries::list(&mut tx, &params, None).await?,
    ))
}

/// Deliveries of one sales order, newest first. Needs `delivery.read`.
#[utoipa::path(get, path = "/sales-orders/{id}/deliveries", operation_id = "list_order_deliveries", security(("bearer" = [])), params(ListParams,
    ("id" = Uuid, Path, description = "Sales order id")), responses(
    (status = 200, body = DeliveryPage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn list_order_deliveries(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(params): ApiQuery<ListParams>,
) -> Result<Json<DeliveryPage>, ApiError> {
    user.require("delivery.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_sales::deliveries::list(&mut tx, &params, Some(id)).await?,
    ))
}

/// One delivery with its lines. Needs `delivery.read`.
#[utoipa::path(get, path = "/deliveries/{id}", operation_id = "get_delivery", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Delivery id")), responses(
    (status = 200, body = SalesDelivery), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get_delivery(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<SalesDelivery>, ApiError> {
    user.require("delivery.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_sales::deliveries::get(&mut tx, id).await?))
}

/// Delivers part or all of a confirmed order: posts the stock issue in the same transaction. Part-delivery is normal.
/// 409 when stock on hand is short, or what is left would not cover another purpose's reservation. Needs `delivery.write`.
#[utoipa::path(post, path = "/sales-orders/{id}/deliveries", operation_id = "create_delivery", security(("bearer" = [])), request_body = DeliveryInput,
    params(("Idempotency-Key" = Option<String>, Header, description = "Optional, 1-64 characters: letters, digits, _ . : -. Repeating the same request with the same key within 24 hours returns the first response; a different body with the same key is 422"), ("id" = Uuid, Path, description = "Sales order id")), responses(
    (status = 201, body = SalesDelivery), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_delivery(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    IdemJson(body, idem): IdemJson<DeliveryInput>,
) -> Result<axum::response::Response, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "delivery.write",
        Scope::Tenant,
        "delivery.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let idem = match idem.begin(&mut tx).await? {
        Begin::Run(i) => i,
        Begin::Replay(r) => return Ok(r),
    };
    let d = atlas_sales::deliveries::create(&mut tx, &actor(&user, &rid), id, body).await?;
    atlas_finance::stock_posting::post_event(
        &mut tx,
        &actor(&user, &rid),
        atlas_finance::stock_posting::Event::Delivery,
        d.header.id,
    )
    .await?;
    let res = idem.finish(&mut tx, StatusCode::CREATED, &d).await?;
    tx.commit().await?;
    Ok(res)
}

/// Reverses a delivery: the stock goes back by a reversing movement and the order's quantities re-open. Once only. Needs `delivery.reverse`.
#[utoipa::path(post, path = "/deliveries/{id}/reverse", operation_id = "reverse_delivery", security(("bearer" = [])), request_body = DeliveryReverseInput,
    params(("id" = Uuid, Path, description = "Delivery id")), responses(
    (status = 200, body = SalesDelivery), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn reverse_delivery(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<DeliveryReverseInput>,
) -> Result<Json<SalesDelivery>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "delivery.reverse",
        Scope::Tenant,
        "delivery.reverse",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let d =
        atlas_sales::deliveries::reverse(&mut tx, &actor(&user, &rid), id, &body.reason).await?;
    atlas_finance::stock_posting::post_event(
        &mut tx,
        &actor(&user, &rid),
        atlas_finance::stock_posting::Event::DeliveryReversal,
        id,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(d))
}
