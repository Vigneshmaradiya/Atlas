//! HTTP layer for accounts payable (ADR 0015). The rules live in `atlas_finance::{ap, payments}`; this layer builds the
//! three-way-match inputs from the procurement crate so finance never reads procurement tables (ADR 0012). Atlas
//! makes no compliance claim for any country's accounting or tax rules.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::idempotency::{Begin, IdemJson};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_finance::ap::{
    AccountSettings, AccountSettingsInput, ApSettings, CancelInput, Invoice, InvoiceInput,
    InvoiceListParams, InvoicePage, MatchResult, PoFact, PoFacts,
};
use atlas_finance::payments::{
    AgingParams, AgingReport, Payment, PaymentInput, PaymentListParams, PaymentPage, Statement,
    StatementParams,
};
use axum::{extract::State, http::StatusCode, Extension, Json};
use serde::Deserialize;
use sqlx::PgConnection;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

fn actor<'a>(user: &AuthUser, rid: &'a RequestId) -> Actor<'a> {
    Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    }
}

/// Reads the order and its receipts through the procurement crate. Received quantity is converted from the product's
/// unit to the unit the order line is written in.
async fn facts(c: &mut PgConnection, po_id: Uuid) -> Result<PoFacts, ApiError> {
    let po = atlas_procurement::get(c, po_id).await?;
    Ok(PoFacts {
        purchase_order_id: po.header.id,
        company_id: po.header.company_id,
        supplier_id: po.header.supplier_id,
        currency: po.header.currency.clone(),
        status: po.header.status.clone(),
        lines: po
            .lines
            .iter()
            .map(|l| PoFact {
                line_no: l.line_no,
                product_id: l.product_id,
                ordered: l.quantity,
                received: l.received_quantity / l.uom_factor,
                unit_price: l.unit_price,
                tax_rate: l.tax_rate,
                tax_code_id: l.tax_code_id,
                tax_group_id: l.tax_group_id,
            })
            .collect(),
    })
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct CompanyQuery {
    pub company_id: Uuid,
}

#[derive(Deserialize, ToSchema)]
pub struct PostInvoiceInput {
    /// Needed to post an invoice whose three-way match failed. Only a user with `supplier_invoice.override_match`
    /// may give it. 1-500 characters; recorded on the invoice and in the audit log.
    pub override_reason: Option<String>,
}

/// The account mapping posting uses, for one company (all entries empty when never set). Needs `finance.read`.
#[utoipa::path(get, path = "/finance/account-settings", operation_id = "get_finance_account_settings", security(("bearer" = [])), params(CompanyQuery), responses(
    (status = 200, body = AccountSettings), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn get_account_settings(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(q): ApiQuery<CompanyQuery>,
) -> Result<Json<AccountSettings>, ApiError> {
    user.require("finance.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_finance::ap::get_account_settings(&mut tx, q.company_id).await?,
    ))
}

/// Replaces the mapping (payable and GRNI: liability, expense: expense, bank: asset; all active and postable).
/// Leaving one out clears it, and posting that needs it then refuses. Needs `finance.settings`.
#[utoipa::path(put, path = "/finance/account-settings", operation_id = "put_finance_account_settings", security(("bearer" = [])), request_body = AccountSettingsInput, responses(
    (status = 200, body = AccountSettings), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn put_account_settings(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<AccountSettingsInput>,
) -> Result<Json<AccountSettings>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "finance.settings",
        Scope::Tenant,
        "finance_account_settings.update",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let r = atlas_finance::ap::put_account_settings(&mut tx, &actor(&user, &rid), body).await?;
    tx.commit().await?;
    Ok(Json(r))
}

/// The tenant's three-way match tolerance in percent (default 0). Needs `finance.read`.
#[utoipa::path(get, path = "/finance/ap-settings", operation_id = "get_ap_settings", security(("bearer" = [])), responses(
    (status = 200, body = ApSettings), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn get_ap_settings(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<ApSettings>, ApiError> {
    user.require("finance.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(ApSettings {
        match_tolerance_percent: atlas_finance::ap::tolerance(&mut tx).await?,
    }))
}

/// Sets the match tolerance (0-100 percent). Needs `finance.settings`.
#[utoipa::path(put, path = "/finance/ap-settings", operation_id = "put_ap_settings", security(("bearer" = [])), request_body = ApSettings, responses(
    (status = 200, body = ApSettings), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn put_ap_settings(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<ApSettings>,
) -> Result<Json<ApSettings>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "finance.settings",
        Scope::Tenant,
        "finance_ap_settings.update",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let r = atlas_finance::ap::put_tolerance(&mut tx, &actor(&user, &rid), body).await?;
    tx.commit().await?;
    Ok(Json(r))
}

/// Supplier invoices, newest first, with company, supplier and status filters. Needs `finance.read`.
#[utoipa::path(get, path = "/supplier-invoices", operation_id = "list_supplier_invoices", security(("bearer" = [])), params(InvoiceListParams), responses(
    (status = 200, body = InvoicePage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn list_invoices(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<InvoiceListParams>,
) -> Result<Json<InvoicePage>, ApiError> {
    user.require("finance.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_finance::ap::list_invoices(&mut tx, &p).await?))
}

/// One invoice with its lines. Needs `finance.read`.
#[utoipa::path(get, path = "/supplier-invoices/{id}", operation_id = "get_supplier_invoice", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Invoice id")), responses(
    (status = 200, body = Invoice), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get_invoice(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Invoice>, ApiError> {
    user.require("finance.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_finance::ap::get_invoice(&mut tx, id).await?))
}

/// Enters a draft invoice against an approved purchase order. The supplier's own number must be unique per supplier
/// (409). Needs `supplier_invoice.write`.
#[utoipa::path(post, path = "/supplier-invoices", operation_id = "create_supplier_invoice", security(("bearer" = [])), params(("Idempotency-Key" = Option<String>, Header, description = "Optional, 1-64 characters: letters, digits, _ . : -. Repeating the same request with the same key within 24 hours returns the first response; a different body with the same key is 422")), request_body = InvoiceInput, responses(
    (status = 201, body = Invoice), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_invoice(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    IdemJson(body, idem): IdemJson<InvoiceInput>,
) -> Result<axum::response::Response, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "supplier_invoice.write",
        Scope::Tenant,
        "supplier_invoice.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let idem = match idem.begin(&mut tx).await? {
        Begin::Run(i) => i,
        Begin::Replay(r) => return Ok(r),
    };
    let f = facts(&mut tx, body.purchase_order_id).await?;
    let inv = atlas_finance::ap::create_invoice(&mut tx, &actor(&user, &rid), body, &f).await?;
    let res = idem.finish(&mut tx, StatusCode::CREATED, &inv).await?;
    tx.commit().await?;
    Ok(res)
}

/// Compares the invoice with the order and its receipts without posting: ordered, received and invoiced quantities
/// and prices, with the tenant's tolerance. Needs `finance.read`.
#[utoipa::path(get, path = "/supplier-invoices/{id}/match", operation_id = "match_supplier_invoice", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Invoice id")), responses(
    (status = 200, body = MatchResult), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn match_invoice(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<MatchResult>, ApiError> {
    user.require("finance.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    let inv = atlas_finance::ap::get_invoice(&mut tx, id).await?;
    let f = facts(&mut tx, inv.header.purchase_order_id).await?;
    Ok(Json(
        atlas_finance::ap::match_invoice(&mut tx, id, &f).await?,
    ))
}

/// Posts a draft invoice and its journal entry in one transaction. 409 when the caller entered it, when the account
/// mapping is incomplete, or when the three-way match fails and no override is given; an override needs
/// `supplier_invoice.override_match` (403 without it) and a reason. Needs `supplier_invoice.post`.
#[utoipa::path(post, path = "/supplier-invoices/{id}/post", operation_id = "post_supplier_invoice", security(("bearer" = [])), request_body = PostInvoiceInput,
    params(("id" = Uuid, Path, description = "Invoice id")), responses(
    (status = 200, body = Invoice), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn post_invoice(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<PostInvoiceInput>,
) -> Result<Json<Invoice>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "supplier_invoice.post",
        Scope::Tenant,
        "supplier_invoice.post",
    )
    .await?;
    let may = user
        .require("supplier_invoice.override_match", Scope::Tenant)
        .is_ok();
    let mut tx = s.tenant_tx(&user).await?;
    let po = atlas_finance::ap::get_invoice(&mut tx, id)
        .await?
        .header
        .purchase_order_id;
    let f = facts(&mut tx, po).await?;
    let inv = atlas_finance::ap::post_invoice(
        &mut tx,
        &actor(&user, &rid),
        id,
        &f,
        body.override_reason.as_deref(),
        may,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(inv))
}

/// Cancels a posted invoice by a linked reversing journal entry. 409 when it has payments or the caller posted it.
/// Needs `supplier_invoice.post`.
#[utoipa::path(post, path = "/supplier-invoices/{id}/cancel", operation_id = "cancel_supplier_invoice", security(("bearer" = [])), request_body = CancelInput,
    params(("id" = Uuid, Path, description = "Invoice id")), responses(
    (status = 200, body = Invoice), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn cancel_invoice(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<CancelInput>,
) -> Result<Json<Invoice>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "supplier_invoice.post",
        Scope::Tenant,
        "supplier_invoice.cancel",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let inv = atlas_finance::ap::cancel_invoice(&mut tx, &actor(&user, &rid), id, body).await?;
    tx.commit().await?;
    Ok(Json(inv))
}

/// Supplier payments, newest first. Needs `finance.read`.
#[utoipa::path(get, path = "/supplier-payments", operation_id = "list_supplier_payments", security(("bearer" = [])), params(PaymentListParams), responses(
    (status = 200, body = PaymentPage), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn list_payments(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<PaymentListParams>,
) -> Result<Json<PaymentPage>, ApiError> {
    user.require("finance.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_finance::payments::list_payments(&mut tx, &p).await?,
    ))
}

/// One payment with its allocations. Needs `finance.read`.
#[utoipa::path(get, path = "/supplier-payments/{id}", operation_id = "get_supplier_payment", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Payment id")), responses(
    (status = 200, body = Payment), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn get_payment(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Payment>, ApiError> {
    user.require("finance.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_finance::payments::get_payment(&mut tx, id).await?,
    ))
}

/// Enters a draft payment, in full or in part, of posted invoices of one supplier. Needs `payment.write`.
#[utoipa::path(post, path = "/supplier-payments", operation_id = "create_supplier_payment", security(("bearer" = [])), params(("Idempotency-Key" = Option<String>, Header, description = "Optional, 1-64 characters: letters, digits, _ . : -. Repeating the same request with the same key within 24 hours returns the first response; a different body with the same key is 422")), request_body = PaymentInput, responses(
    (status = 201, body = Payment), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn create_payment(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    IdemJson(body, idem): IdemJson<PaymentInput>,
) -> Result<axum::response::Response, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "payment.write",
        Scope::Tenant,
        "supplier_payment.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let idem = match idem.begin(&mut tx).await? {
        Begin::Run(i) => i,
        Begin::Replay(r) => return Ok(r),
    };
    let p = atlas_finance::payments::create_payment(&mut tx, &actor(&user, &rid), body).await?;
    let res = idem.finish(&mut tx, StatusCode::CREATED, &p).await?;
    tx.commit().await?;
    Ok(res)
}

/// Posts a draft payment and its journal entry (debit payable, credit bank). 409 when the caller entered it or the
/// account mapping is incomplete. Needs `payment.post`.
#[utoipa::path(post, path = "/supplier-payments/{id}/post", operation_id = "post_supplier_payment", security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Payment id")), responses(
    (status = 200, body = Payment), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
pub async fn post_payment(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Payment>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "payment.post",
        Scope::Tenant,
        "supplier_payment.post",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let p = atlas_finance::payments::post_payment(&mut tx, &actor(&user, &rid), id).await?;
    tx.commit().await?;
    Ok(Json(p))
}

/// Open posted invoices with days past due and the buckets current, 1-30, 31-60 and 61+, per supplier. Needs `finance.read`.
#[utoipa::path(get, path = "/ap/aging", operation_id = "get_ap_aging", security(("bearer" = [])), params(AgingParams), responses(
    (status = 200, body = AgingReport), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn aging(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(p): ApiQuery<AgingParams>,
) -> Result<Json<AgingReport>, ApiError> {
    user.require("finance.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_finance::payments::aging(&mut tx, &p).await?))
}

/// A supplier's statement for one company and currency: opening balance, posted invoices, cancellations and payments
/// in the range with a running balance owed. Needs `finance.read`.
#[utoipa::path(get, path = "/suppliers/{id}/statement", operation_id = "get_supplier_statement", security(("bearer" = [])), params(
    ("id" = Uuid, Path, description = "Supplier id"), StatementParams), responses(
    (status = 200, body = Statement), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody),
    (status = 404, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn statement(
    State(s): State<AppState>,
    user: AuthUser,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(p): ApiQuery<StatementParams>,
) -> Result<Json<Statement>, ApiError> {
    user.require("finance.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(
        atlas_finance::payments::statement(&mut tx, id, &p).await?,
    ))
}
