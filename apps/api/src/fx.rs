//! HTTP layer for realised exchange differences (ADR 0062). The rules live in `atlas_finance::fx`. Nothing here writes.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiQuery};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_finance::fx::{Settlement, Side};
use atlas_finance::reval::{RevalPreview, Revaluation};
use axum::{extract::State, http::StatusCode, Extension, Json};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::str::FromStr;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SettlementQuery {
    /// `payment` (supplier invoices) or `receipt` (customer invoices).
    pub kind: Side,
    pub company_id: Uuid,
    /// The payment or receipt date; the settlement rate is the one on or before it.
    pub date: NaiveDate,
    /// Comma-separated `invoice_id:amount` pairs, amounts in the invoices' currency.
    pub allocations: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SettlementPreview {
    #[serde(flatten)]
    pub settlement: Settlement,
    /// False when a foreign-currency settlement lacks the gain or loss account (posting would be refused).
    pub accounts_configured: bool,
}

/// What settling these invoices would book: each part at the invoice's rate and at the settlement-date rate, and the exchange
/// gain or loss. Writes nothing. Needs `finance.read` for a payment, `customer_invoice.read` for a receipt.
#[utoipa::path(get, path = "/fx/settlement-preview", operation_id = "get_settlement_preview", security(("bearer" = [])), params(SettlementQuery), responses(
    (status = 200, body = SettlementPreview), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn settlement_preview(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(q): ApiQuery<SettlementQuery>,
) -> Result<Json<SettlementPreview>, ApiError> {
    // The receipt and payment forms are open to people who can read those invoices.
    user.require(
        match q.kind {
            Side::Payment => "finance.read",
            Side::Receipt => "customer_invoice.read",
        },
        Scope::Tenant,
    )?;
    let bad = |m: &str| ApiError::Validation(m.into());
    let mut allocs = Vec::new();
    for part in q.allocations.split(',').filter(|p| !p.is_empty()) {
        let (id, amount) = part
            .split_once(':')
            .ok_or_else(|| bad("allocations are invoice_id:amount"))?;
        let id = Uuid::parse_str(id).map_err(|_| bad("an invoice id is not valid"))?;
        let amount = Decimal::from_str(amount).map_err(|_| bad("an amount is not a number"))?;
        if amount <= Decimal::ZERO || amount >= Decimal::from(1_000_000_000_000_i64) {
            return Err(bad("an amount must be above 0"));
        }
        allocs.push((id, amount));
    }
    if allocs.is_empty() || allocs.len() > 200 {
        return Err(bad("give 1-200 allocations"));
    }
    let mut tx = s.tenant_tx(&user).await?;
    let settlement =
        atlas_finance::fx::settlement(&mut tx, q.kind, q.company_id, q.date, &allocs).await?;
    let m = atlas_finance::ap::get_account_settings(&mut tx, q.company_id).await?;
    Ok(Json(SettlementPreview {
        accounts_configured: m.fx_gain_account_id.is_some() && m.fx_loss_account_id.is_some(),
        settlement,
    }))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RevaluationQuery {
    pub company_id: Uuid,
    /// The day to value at; the rate is the newest on or before it. Default today.
    pub as_of: Option<NaiveDate>,
}

/// Open foreign-currency receivables and payables as of a day: booked rate and value, current rate and value, the difference per
/// invoice and in total. Writes nothing. Needs `finance.read`.
#[utoipa::path(get, path = "/fx/revaluation-preview", operation_id = "get_revaluation_preview", security(("bearer" = [])), params(RevaluationQuery), responses(
    (status = 200, body = RevalPreview), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn revaluation_preview(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(q): ApiQuery<RevaluationQuery>,
) -> Result<Json<RevalPreview>, ApiError> {
    user.require("finance.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    let as_of = q.as_of.unwrap_or_else(atlas_currency::today);
    Ok(Json(
        atlas_finance::reval::preview(&mut tx, q.company_id, as_of).await?,
    ))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RevaluationInput {
    pub company_id: Uuid,
    pub as_of: NaiveDate,
}

/// Posts the revaluation of a day: one entry dated that day and its reversal dated the next day, both in the base currency, in one
/// transaction. 409 when the day was already revalued, nothing differs, an account is not set, or no open period covers a date.
/// Needs `journal.post`.
#[utoipa::path(post, path = "/fx/revaluation", operation_id = "post_revaluation", security(("bearer" = [])), request_body = RevaluationInput, responses(
    (status = 201, body = Revaluation), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn post_revaluation(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<RevaluationInput>,
) -> Result<(StatusCode, Json<Revaluation>), ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "journal.post",
        Scope::Tenant,
        "fx_revaluation.post",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let a = Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    };
    let r = atlas_finance::reval::post(&mut tx, &a, body.company_id, body.as_of).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(r)))
}
