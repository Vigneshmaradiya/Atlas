//! HTTP layer for currencies and exchange rates (ADR 0057). The rules live in `atlas_currency`. Rates are daily reference data,
//! never real-time quotes. Reads need `currency.read` (everyone); changes need `currency.write`.
use crate::auth::{AppState, AuthUser, RequestId, Scope};
use crate::extract::{ApiJson, ApiPath, ApiQuery};
use crate::system::ErrorBody;
use atlas_audit::Actor;
use atlas_currency::ecb::FetchOutcome;
use atlas_currency::{
    today, Conversion, Currency, CurrencySettings, CurrencySettingsInput, DocKind, NaiveDate,
    Quote, Rate, RateFilter, RateInput,
};
use atlas_errors::ApiError;
use axum::{extract::State, http::StatusCode, Extension, Json};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

fn actor<'a>(user: &AuthUser, rid: &'a RequestId) -> Actor<'a> {
    Actor {
        user_id: user.user_id,
        request_id: &rid.0,
    }
}

/// The currencies to triangulate through before EUR: the company's base when one is named.
async fn via(c: &mut sqlx::PgConnection, company: Option<Uuid>) -> Result<Vec<String>, ApiError> {
    Ok(match company {
        Some(id) => vec![atlas_currency::base_currency(c, id).await?],
        None => Vec::new(),
    })
}

/// The ISO 4217 catalogue: code, name, symbol and minor units. Global reference data. Needs `currency.read`.
#[utoipa::path(get, path = "/currencies", operation_id = "list_currencies", security(("bearer" = [])), responses(
    (status = 200, body = Vec<Currency>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<Vec<Currency>>, ApiError> {
    user.require("currency.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_currency::list_currencies(&mut tx).await?))
}

/// Stored exchange rates, newest first. 1 unit of `from_currency` = `rate` units of `to_currency`. Needs `currency.read`.
#[utoipa::path(get, path = "/currencies/rates", operation_id = "list_exchange_rates", security(("bearer" = [])), params(RateFilter), responses(
    (status = 200, body = Vec<Rate>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn list_rates(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(f): ApiQuery<RateFilter>,
) -> Result<Json<Vec<Rate>>, ApiError> {
    user.require("currency.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_currency::list_rates(&mut tx, &f).await?))
}

/// Adds a manual rate (rates are append-only; the newest row of a day wins). Needs `currency.write`.
#[utoipa::path(post, path = "/currencies/rates", operation_id = "add_exchange_rate", security(("bearer" = [])), request_body = RateInput, responses(
    (status = 201, body = Rate), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn add_rate(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<RateInput>,
) -> Result<(StatusCode, Json<Rate>), ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "currency.write",
        Scope::Tenant,
        "exchange_rate.create",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let v = atlas_currency::add_rate(&mut tx, &actor(&user, &rid), body, today()).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(v)))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RateQuery {
    pub from: String,
    pub to: String,
    /// The rate on or before this day; default today.
    pub date: Option<NaiveDate>,
    /// Also triangulate through this company's base currency (then EUR).
    pub company_id: Option<Uuid>,
}

/// The rate to turn `from` into `to` on `date`: direct, inverse, or triangulated (see ADR 0057). 422 when none exists on or
/// before the date. Daily reference rates, not real-time. Needs `currency.read`.
#[utoipa::path(get, path = "/currencies/rate", operation_id = "get_exchange_rate", security(("bearer" = [])), params(RateQuery), responses(
    (status = 200, body = Quote), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn get_rate(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(q): ApiQuery<RateQuery>,
) -> Result<Json<Quote>, ApiError> {
    user.require("currency.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    let (from, to) = (q.from.trim().to_uppercase(), q.to.trim().to_uppercase());
    atlas_currency::get_currency(&mut tx, &from).await?;
    atlas_currency::get_currency(&mut tx, &to).await?;
    let via = via(&mut tx, q.company_id).await?;
    let via: Vec<&str> = via.iter().map(String::as_str).collect();
    let date = q.date.unwrap_or_else(today);
    Ok(Json(
        atlas_currency::lookup(&mut tx, &from, &to, date, &via).await?,
    ))
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ConvertQuery {
    /// The amount in `from`; a decimal such as `100.50`.
    #[param(value_type = String)]
    pub amount: Decimal,
    pub from: String,
    pub to: String,
    /// The rate on or before this day; default today.
    pub date: Option<NaiveDate>,
    /// Also triangulate through this company's base currency (then EUR).
    pub company_id: Option<Uuid>,
}

/// Converts an amount at the rate of a date, rounded half away from zero to the target currency's minor units. Needs `currency.read`.
#[utoipa::path(get, path = "/currencies/convert", operation_id = "convert_currency", security(("bearer" = [])), params(ConvertQuery), responses(
    (status = 200, body = Conversion), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn convert(
    State(s): State<AppState>,
    user: AuthUser,
    ApiQuery(q): ApiQuery<ConvertQuery>,
) -> Result<Json<Conversion>, ApiError> {
    user.require("currency.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    let via = via(&mut tx, q.company_id).await?;
    let via: Vec<&str> = via.iter().map(String::as_str).collect();
    let date = q.date.unwrap_or_else(today);
    Ok(Json(
        atlas_currency::convert(&mut tx, q.amount, &q.from, &q.to, date, &via).await?,
    ))
}

/// Whether the daily ECB fetch is on, and what the last attempt did. Needs `currency.read`.
#[utoipa::path(get, path = "/currencies/settings", operation_id = "get_currency_settings", security(("bearer" = [])), responses(
    (status = 200, body = CurrencySettings), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn get_settings(
    State(s): State<AppState>,
    user: AuthUser,
) -> Result<Json<CurrencySettings>, ApiError> {
    user.require("currency.read", Scope::Tenant)?;
    let mut tx = s.tenant_tx(&user).await?;
    Ok(Json(atlas_currency::get_settings(&mut tx).await?))
}

/// Switches the daily fetch of ECB reference rates on or off (default off: nothing calls out unless asked). Needs `currency.write`.
#[utoipa::path(put, path = "/currencies/settings", operation_id = "set_currency_settings", security(("bearer" = [])), request_body = CurrencySettingsInput, responses(
    (status = 200, body = CurrencySettings), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn put_settings(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<CurrencySettingsInput>,
) -> Result<Json<CurrencySettings>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "currency.write",
        Scope::Tenant,
        "currency_settings.update",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let v = atlas_currency::set_auto_update(&mut tx, &actor(&user, &rid), body.auto_update).await?;
    tx.commit().await?;
    Ok(Json(v))
}

/// Fetches the ECB daily reference rates now (even when the automatic update is off: someone asked). A failure is recorded and
/// returned as `status: error`, not as an HTTP error. Needs `currency.write`.
#[utoipa::path(post, path = "/currencies/fetch", operation_id = "fetch_exchange_rates", security(("bearer" = [])), responses(
    (status = 200, body = FetchOutcome), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
pub async fn fetch_now(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
) -> Result<Json<FetchOutcome>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "currency.write",
        Scope::Tenant,
        "exchange_rate.fetch",
    )
    .await?;
    // The network call happens before any transaction opens.
    let got = atlas_currency::ecb::fetch(&atlas_currency::ecb::url_from_env()).await;
    let mut tx = s.tenant_tx(&user).await?;
    let out = atlas_currency::ecb::apply(&mut tx, Some((user.user_id, &rid.0)), got).await?;
    tx.commit().await?;
    Ok(Json(out))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct BaseCurrencyInput {
    /// A code from the catalogue.
    pub currency: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BaseCurrency {
    pub company_id: Uuid,
    pub base_currency: String,
}

/// Sets a company's base (ledger) currency. 409 once it posted entries in another currency. Needs `currency.write`.
#[utoipa::path(put, path = "/companies/{id}/base-currency", operation_id = "set_base_currency", security(("bearer" = [])), request_body = BaseCurrencyInput,
    params(("id" = Uuid, Path, description = "Company id")), responses(
    (status = 200, body = BaseCurrency), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn set_base(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(body): ApiJson<BaseCurrencyInput>,
) -> Result<Json<BaseCurrency>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        "currency.write",
        Scope::Tenant,
        "company.base_currency",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let code =
        atlas_currency::set_base_currency(&mut tx, &actor(&user, &rid), id, &body.currency).await?;
    tx.commit().await?;
    Ok(Json(BaseCurrency {
        company_id: id,
        base_currency: code,
    }))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DocumentRateInput {
    pub kind: DocKind,
    pub id: Uuid,
    /// 1 document-currency unit in base-currency units.
    #[schema(value_type = String)]
    pub rate: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DocumentRate {
    #[schema(value_type = String)]
    pub rate: Decimal,
}

/// Sets the exchange rate of a DRAFT document (purchase order, quotation, sales order, customer or supplier invoice); frozen after
/// that. Needs the document's own write permission.
#[utoipa::path(put, path = "/currencies/document-rate", operation_id = "set_document_rate", security(("bearer" = [])), request_body = DocumentRateInput, responses(
    (status = 200, body = DocumentRate), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody),
    (status = 409, body = ErrorBody), (status = 422, body = ErrorBody)))]
pub async fn set_document_rate(
    State(s): State<AppState>,
    user: AuthUser,
    Extension(rid): Extension<RequestId>,
    ApiJson(body): ApiJson<DocumentRateInput>,
) -> Result<Json<DocumentRate>, ApiError> {
    user.authorize(
        &s,
        &rid.0,
        body.kind.permission(),
        Scope::Tenant,
        "document.exchange_rate",
    )
    .await?;
    let mut tx = s.tenant_tx(&user).await?;
    let rate = atlas_currency::set_document_rate(
        &mut tx,
        &actor(&user, &rid),
        body.kind,
        body.id,
        body.rate,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(DocumentRate { rate }))
}
