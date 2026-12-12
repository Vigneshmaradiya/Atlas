//! HTTP layer for accounts receivable (ADR 0038). The rules live in `atlas_finance::ar`; this layer builds the delivered
//! facts from the sales crate so finance never reads sales logic (ADR 0020). Atlas makes no compliance claim for any
//! country's accounting or tax rules.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::idempotency::{Begin, IdemJson};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_finance::ar::{
    ArAgingReport, ArStatement, CustomerInvoice, CustomerInvoiceInput, CustomerInvoiceListParams,
    CustomerInvoicePage, CustomerReceipt, CustomerReceiptInput, CustomerReceiptPage, OrderBilling,
    ReceiptListParams, SoFact, SoFacts, VoidInput,
};
use atlas_finance::payments::{AgingParams, StatementParams};
use atlas_sales::ListParams;
use axum::{extract::State, http::StatusCode, Extension, Json};
use sqlx::PgConnection;
use uuid::Uuid;

fn actor<'a>(user: &AuthUser, rid: &'a RequestId) -> Actor<'a> {
    Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    }
}

/// Reads the order and its non-reversed deliveries through the sales crate.
async fn facts(c: &mut PgConnection, order_id: Uuid) -> Result<SoFacts, ApiError> {
    let order = atlas_sales::orders::get(c, order_id).await?;
    let mut lines = Vec::new();
    let mut offset = 0;
    loop {
        let page = atlas_sales::deliveries::list(
            c,
            &ListParams {
                limit: Some(200),
                offset: Some(offset),
                ..Default::default()
            },
            Some(order_id),
        )
        .await?;
        for h in page.items.iter().filter(|h| h.reversal_reason.is_none()) {
            let d = atlas_sales::deliveries::get(c, h.id).await?;
            for l in d.lines {
                let Some(ol) = order.lines.iter().find(|o| o.id == l.sales_order_line_id) else {
                    continue;
                };
                lines.push(SoFact {
                    delivery_id: h.id,
                    delivery_number: h.number.clone(),
                    sales_order_line_id: l.sales_order_line_id,
                    line_no: ol.line_no,
                    product_id: l.product_id,
                    sku: l.sku,
                    product_name: l.product_name,
                    delivered: l.quantity,
                    unit_price: ol.unit_price,
                    tax_code_id: ol.tax_code_id,
                    tax_group_id: ol.tax_group_id,
                });
            }
        }
        offset += 200;
        if offset >= page.total {
            break;
        }
    }
    Ok(SoFacts {
        sales_order_id: order.header.id,
        company_id: order.header.company_id,
        customer_id: order.header.customer_id,
        currency: order.header.currency.clone(),
        lines,
    })
}

/// What a sales order has delivered, invoiced and still has to invoice, per delivery line, with its invoices and an
/// overall status (nothing_delivered, not_invoiced, partly_invoiced, invoiced). Also prefills the invoice form.
/// Needs `customer_invoice.read`.
#[utoipa::path(get, path = "/sales-orders/{id}/billing", operation_id = "get_order_billing", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Sales order id")), responses(
    (status = 200, body = OrderBilling), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn order_billing(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<OrderBilling>, ApiError> {
    user.require("customer_invoice.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    let f = facts(&mut tx, id).await?;
    Ok(Json(atlas_finance::ar::billing(&mut tx, &f).await?))
}

/// Customer invoices, newest first, with company, customer, order and status filters. Needs `customer_invoice.read`.
#[utoipa::path(get, path = "/customer-invoices", operation_id = "list_customer_invoices", security(("bearer" = [])), params(CustomerInvoiceListParams), responses(
    (status = 200, body = CustomerInvoicePage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn list_invoices(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<CustomerInvoiceListParams>,
) -> Result<Json<CustomerInvoicePage>, ApiError> {
    user.require("customer_invoice.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_finance::ar::list_invoices(&mut tx, &p).await?))
}

/// One customer invoice with its lines. Needs `customer_invoice.read`.
#[utoipa::path(get, path = "/customer-invoices/{id}", operation_id = "get_customer_invoice", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Invoice id")), responses(
    (status = 200, body = CustomerInvoice), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get_invoice(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<CustomerInvoice>, ApiError> {
    user.require("customer_invoice.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_finance::ar::get_invoice(&mut tx, id).await?))
}

/// Enters a draft invoice for part or all of what a sales order delivered and has not yet invoiced (409 beyond that).
/// Needs `customer_invoice.write`.
#[utoipa::path(post, path = "/customer-invoices", operation_id = "create_customer_invoice", security(("bearer" = [])), params(("Idempotency-Key" = Option<String>, Header, description = "Optional, 1-64 characters: letters, digits, _ . : -. Repeating the same request with the same key within 24 hours returns the first response; a different body with the same key is 422")), request_body = CustomerInvoiceInput, responses(
    (status = 201, body = CustomerInvoice), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_invoice(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    IdemJson(body, idem): IdemJson<CustomerInvoiceInput>,
) -> Result<axum::response::Response, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "customer_invoice.write",
        Scope::Tenant,
        "customer_invoice.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let idem = match idem.begin(&mut tx).await? {
        Begin::Run(i) => i,
        Begin::Replay(r) => return Ok(r),
    };
    let f = facts(&mut tx, body.sales_order_id).await?;
    let inv = atlas_finance::ar::create_invoice(&mut tx, &actor(&user, &rid), body, &f).await?;
    let res = idem.finish(&mut tx, StatusCode::CREATED, &inv).await?;
    tx.commit().await?;
    Ok(res)
}

/// Posts a draft invoice and its journal entry (debit receivable, credit revenue) in one transaction. 409 when the
/// caller entered it, the account mapping is incomplete, or a delivery behind it was reversed. Needs `customer_invoice.post`.
#[utoipa::path(post, path = "/customer-invoices/{id}/post", operation_id = "post_customer_invoice", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Invoice id")), responses(
    (status = 200, body = CustomerInvoice), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn post_invoice(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<CustomerInvoice>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "customer_invoice.post",
        Scope::Tenant,
        "customer_invoice.post",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let inv = atlas_finance::ar::get_invoice(&mut tx, id).await?;
    let f = facts(&mut tx, inv.header.sales_order_id).await?;
    let r = atlas_finance::ar::post_invoice(&mut tx, &actor(&user, &rid), id, &f).await?;
    tx.commit().await?;
    Ok(Json(r))
}

/// Voids a posted invoice by a linked reversing journal entry. 409 when it has receipts or the caller posted it.
/// Needs `customer_invoice.post`.
#[utoipa::path(post, path = "/customer-invoices/{id}/void", operation_id = "void_customer_invoice", security(("bearer" = [])), request_body = VoidInput,
    params(("id" = Uuid, Path, description = "Invoice id")), responses(
    (status = 200, body = CustomerInvoice), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn void_invoice(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<VoidInput>,
) -> Result<Json<CustomerInvoice>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "customer_invoice.post",
        Scope::Tenant,
        "customer_invoice.void",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let r = atlas_finance::ar::void_invoice(&mut tx, &actor(&user, &rid), id, body).await?;
    tx.commit().await?;
    Ok(Json(r))
}

/// Customer receipts, newest first. Needs `customer_invoice.read`.
#[utoipa::path(get, path = "/customer-receipts", operation_id = "list_customer_receipts", security(("bearer" = [])), params(ReceiptListParams), responses(
    (status = 200, body = CustomerReceiptPage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn list_receipts(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<ReceiptListParams>,
) -> Result<Json<CustomerReceiptPage>, ApiError> {
    user.require("customer_invoice.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_finance::ar::list_receipts(&mut tx, &p).await?))
}

/// One receipt with its allocations. Needs `customer_invoice.read`.
#[utoipa::path(get, path = "/customer-receipts/{id}", operation_id = "get_customer_receipt", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "CustomerReceipt id")), responses(
    (status = 200, body = CustomerReceipt), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get_receipt(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<CustomerReceipt>, ApiError> {
    user.require("customer_invoice.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_finance::ar::get_receipt(&mut tx, id).await?))
}

/// Enters a draft receipt applied, in full or in part, to posted invoices of one customer. 409 when an allocation
/// exceeds what the invoice still has open. Needs `receipt.write`.
#[utoipa::path(post, path = "/customer-receipts", operation_id = "create_customer_receipt", security(("bearer" = [])), params(("Idempotency-Key" = Option<String>, Header, description = "Optional, 1-64 characters: letters, digits, _ . : -. Repeating the same request with the same key within 24 hours returns the first response; a different body with the same key is 422")), request_body = CustomerReceiptInput, responses(
    (status = 201, body = CustomerReceipt), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_receipt(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    IdemJson(body, idem): IdemJson<CustomerReceiptInput>,
) -> Result<axum::response::Response, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "receipt.write",
        Scope::Tenant,
        "customer_receipt.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let idem = match idem.begin(&mut tx).await? {
        Begin::Run(i) => i,
        Begin::Replay(r) => return Ok(r),
    };
    let r = atlas_finance::ar::create_receipt(&mut tx, &actor(&user, &rid), body).await?;
    let res = idem.finish(&mut tx, StatusCode::CREATED, &r).await?;
    tx.commit().await?;
    Ok(res)
}

/// Posts a draft receipt and its journal entry (debit bank, credit receivable). 409 when the caller entered it, an
/// account is unmapped, or the open balance changed. Needs `receipt.post`.
#[utoipa::path(post, path = "/customer-receipts/{id}/post", operation_id = "post_customer_receipt", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "CustomerReceipt id")), responses(
    (status = 200, body = CustomerReceipt), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn post_receipt(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<CustomerReceipt>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "receipt.post",
        Scope::Tenant,
        "customer_receipt.post",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let r = atlas_finance::ar::post_receipt(&mut tx, &actor(&user, &rid), id).await?;
    tx.commit().await?;
    Ok(Json(r))
}

/// Open posted customer invoices with days past due and the buckets current, 1-30, 31-60 and 61+, per customer.
/// Needs `customer_invoice.read`.
#[utoipa::path(get, path = "/ar/aging", operation_id = "get_ar_aging", security(("bearer" = [])), params(AgingParams), responses(
    (status = 200, body = ArAgingReport), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn aging(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<AgingParams>,
) -> Result<Json<ArAgingReport>, ApiError> {
    user.require("customer_invoice.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_finance::ar::aging(&mut tx, &p).await?))
}

/// A customer's statement for one company and currency: opening balance, posted invoices, voids and receipts in the
/// range with a running balance owed. Needs `customer_invoice.read`.
#[utoipa::path(get, path = "/customers/{id}/statement", operation_id = "get_customer_statement", security(("bearer" = [])), params(
    ("id" = Uuid, Path, description = "Customer id"), StatementParams), responses(
    (status = 200, body = ArStatement), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn statement(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(p): ApiQuery<StatementParams>,
) -> Result<Json<ArStatement>, ApiError> {
    user.require("customer_invoice.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_finance::ar::statement(&mut tx, id, &p).await?))
}
