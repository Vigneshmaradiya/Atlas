//! Currencies and exchange rates (ADR 0057): the global ISO 4217 catalogue, the base currency of a company, append-only tenant
//! rates with a documented lookup (direct, inverse, triangulated), conversion with `rust_decimal`, the rate frozen on documents,
//! and (in [`ecb`]) the opt-in daily reference-rate fetch. No accounting-correctness claim: realised and unrealised exchange
//! differences are not built.
use atlas_audit::Actor;
use atlas_errors::ApiError;
pub use chrono::NaiveDate;
use chrono::{DateTime, Utc};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

pub mod ecb;

/// Today (UTC); the default date of a lookup. Re-exported with `NaiveDate` so callers need no direct chrono dependency.
pub fn today() -> NaiveDate {
    Utc::now().date_naive()
}

fn bad(m: impl Into<String>) -> ApiError {
    ApiError::Validation(m.into())
}

/// The pivot the ECB publishes against; the last stop of a triangulation.
pub const PIVOT: &str = "EUR";
/// A rate outside this range is a typo or a broken feed, not a price.
const MIN_RATE: &str = "0.000001";
const MAX_RATE: &str = "100000000";

/// Rounds half away from zero (half up for positive money) to the currency's minor units: the one rounding mode of Atlas
/// money (ADR 0043 and 0057).
pub fn round_to(amount: Decimal, minor_units: u32) -> Decimal {
    amount.round_dp_with_strategy(minor_units, RoundingStrategy::MidpointAwayFromZero)
}

/// Whether a rate is acceptable: positive and inside `0.000001 ..= 100000000`.
pub fn valid_rate(r: Decimal) -> bool {
    r >= MIN_RATE.parse::<Decimal>().unwrap_or_default()
        && r <= MAX_RATE.parse::<Decimal>().unwrap_or_default()
}

// ---- Catalogue ----

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct Currency {
    pub code: String,
    pub name: String,
    pub symbol: String,
    /// ISO 4217 minor units: JPY 0, EUR 2, KWD 3.
    pub minor_units: i16,
}

pub async fn list_currencies(c: &mut PgConnection) -> Result<Vec<Currency>, ApiError> {
    Ok(
        sqlx::query_as("SELECT code, name, symbol, minor_units FROM currencies ORDER BY code")
            .fetch_all(c)
            .await?,
    )
}

/// One currency by code; 422 when it is not in the catalogue.
pub async fn get_currency(c: &mut PgConnection, code: &str) -> Result<Currency, ApiError> {
    sqlx::query_as("SELECT code, name, symbol, minor_units FROM currencies WHERE code = $1")
        .bind(code)
        .fetch_optional(c)
        .await?
        .ok_or_else(|| bad(format!("{code} is not a known currency")))
}

pub async fn minor_units(c: &mut PgConnection, code: &str) -> Result<u32, ApiError> {
    Ok(get_currency(c, code).await?.minor_units as u32)
}

// ---- Base currency ----

/// The ledger currency of a company.
pub async fn base_currency(c: &mut PgConnection, company: Uuid) -> Result<String, ApiError> {
    sqlx::query_scalar("SELECT base_currency FROM companies WHERE id = $1")
        .bind(company)
        .fetch_optional(c)
        .await?
        .ok_or(ApiError::NotFound("company"))
}

/// Sets the base currency. Refused (409) once the company has a posted journal entry in another currency: the ledger would
/// then mix two currencies.
pub async fn set_base_currency(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    company: Uuid,
    code: &str,
) -> Result<String, ApiError> {
    let code = code.trim().to_uppercase();
    get_currency(c, &code).await?;
    let old = base_currency(c, company).await?;
    if old == code {
        return Ok(code);
    }
    let other: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM journal_entries WHERE company_id = $1 AND status = 'posted' AND currency <> $2)",
    )
    .bind(company)
    .bind(&code)
    .fetch_one(&mut *c)
    .await?;
    if other {
        return Err(ApiError::Conflict(format!(
            "this company already posted entries in another currency; its base currency stays {old}"
        )));
    }
    sqlx::query("UPDATE companies SET base_currency = $2 WHERE id = $1")
        .bind(company)
        .bind(&code)
        .execute(&mut *c)
        .await?;
    actor
        .record(
            c,
            "company.base_currency_set",
            "company",
            company,
            json!({ "from": old, "to": code }),
        )
        .await?;
    Ok(code)
}

// ---- Rates ----

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct Rate {
    pub id: Uuid,
    pub from_currency: String,
    pub to_currency: String,
    /// 1 unit of `from_currency` is this many units of `to_currency`.
    #[schema(value_type = String)]
    pub rate: Decimal,
    pub rate_date: NaiveDate,
    /// `manual` or `ecb`.
    pub source: String,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RateInput {
    pub from_currency: String,
    pub to_currency: String,
    /// 1 unit of `from_currency` is this many units of `to_currency`; positive, at most 10 decimal places.
    #[schema(value_type = String)]
    pub rate: Decimal,
    pub rate_date: NaiveDate,
}

/// Adds a manual rate. Rates are never edited: a correction is a newer row (the newest row of a day wins).
pub async fn add_rate(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: RateInput,
    today: NaiveDate,
) -> Result<Rate, ApiError> {
    let (from, to) = (
        input.from_currency.trim().to_uppercase(),
        input.to_currency.trim().to_uppercase(),
    );
    if from == to {
        return Err(bad("choose two different currencies"));
    }
    get_currency(c, &from).await?;
    get_currency(c, &to).await?;
    if !valid_rate(input.rate) {
        return Err(bad(format!(
            "the rate must be between {MIN_RATE} and {MAX_RATE}"
        )));
    }
    if input.rate.normalize().scale() > 10 {
        return Err(bad("the rate has at most 10 decimal places"));
    }
    if input.rate_date > today.succ_opt().unwrap_or(today) {
        return Err(bad("the rate date cannot be in the future"));
    }
    let r: Rate = sqlx::query_as(
        "INSERT INTO exchange_rates (tenant_id, from_currency, to_currency, rate, rate_date, source, created_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, 'manual', $5) RETURNING id, from_currency, to_currency, rate, rate_date, source, created_by, created_at",
    )
    .bind(&from)
    .bind(&to)
    .bind(input.rate)
    .bind(input.rate_date)
    .bind(actor.user_id)
    .fetch_one(&mut *c)
    .await?;
    actor
        .record(
            c,
            "exchange_rate.created",
            "exchange_rate",
            r.id,
            json!({ "from": from, "to": to, "rate": r.rate.to_string(), "rate_date": r.rate_date, "source": "manual" }),
        )
        .await?;
    Ok(r)
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RateFilter {
    pub from_currency: Option<String>,
    pub to_currency: Option<String>,
    /// Only rates dated on or after this day.
    pub date_from: Option<NaiveDate>,
    /// Only rates dated on or before this day.
    pub date_to: Option<NaiveDate>,
    /// At most this many rows, newest first (default 200, at most 1000).
    pub limit: Option<i64>,
}

pub async fn list_rates(c: &mut PgConnection, f: &RateFilter) -> Result<Vec<Rate>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT id, from_currency, to_currency, rate, rate_date, source, created_by, created_at FROM exchange_rates
          WHERE ($1::text IS NULL OR from_currency = $1) AND ($2::text IS NULL OR to_currency = $2)
            AND ($3::date IS NULL OR rate_date >= $3) AND ($4::date IS NULL OR rate_date <= $4)
          ORDER BY rate_date DESC, created_at DESC, id LIMIT $5",
    )
    .bind(f.from_currency.as_deref().map(str::to_uppercase))
    .bind(f.to_currency.as_deref().map(str::to_uppercase))
    .bind(f.date_from)
    .bind(f.date_to)
    .bind(f.limit.unwrap_or(200).clamp(1, 1000))
    .fetch_all(c)
    .await?)
}

/// What a lookup found.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Quote {
    pub from_currency: String,
    pub to_currency: String,
    /// 1 unit of `from_currency` in `to_currency`, at full precision.
    #[schema(value_type = String)]
    pub rate: Decimal,
    /// The date of the (oldest) stored rate behind it; never later than the requested date.
    pub rate_date: NaiveDate,
    /// `same`, `direct`, `inverse`, or `via EUR` / `via <base>` (each leg direct or inverse).
    pub path: String,
}

/// The newest stored rate for `a -> b` dated on or before `date` (newest row of the newest day).
async fn leg(
    c: &mut PgConnection,
    a: &str,
    b: &str,
    date: NaiveDate,
) -> Result<Option<(Decimal, NaiveDate, bool)>, ApiError> {
    let direct: Option<(Decimal, NaiveDate)> = sqlx::query_as(
        "SELECT rate, rate_date FROM exchange_rates WHERE from_currency = $1 AND to_currency = $2 AND rate_date <= $3
          ORDER BY rate_date DESC, created_at DESC, id DESC LIMIT 1",
    )
    .bind(a)
    .bind(b)
    .bind(date)
    .fetch_optional(&mut *c)
    .await?;
    let inverse: Option<(Decimal, NaiveDate)> = sqlx::query_as(
        "SELECT rate, rate_date FROM exchange_rates WHERE from_currency = $1 AND to_currency = $2 AND rate_date <= $3
          ORDER BY rate_date DESC, created_at DESC, id DESC LIMIT 1",
    )
    .bind(b)
    .bind(a)
    .bind(date)
    .fetch_optional(&mut *c)
    .await?;
    Ok(match (direct, inverse) {
        // The later date wins; on a tie the direct rate does.
        (Some((r, d)), Some((_, di))) if d >= di => Some((r, d, false)),
        (_, Some((r, d))) => Some((Decimal::ONE / r, d, true)),
        (Some((r, d)), None) => Some((r, d, false)),
        (None, None) => None,
    })
}

/// The rate to turn `from` into `to` on `date`: same currency, then direct or inverse (the later date wins), then
/// triangulation through each currency in `via` in order (company base, then EUR). 422 when nothing exists on or before `date`.
pub async fn lookup(
    c: &mut PgConnection,
    from: &str,
    to: &str,
    date: NaiveDate,
    via: &[&str],
) -> Result<Quote, ApiError> {
    let quote = |rate, rate_date, path: &str| Quote {
        from_currency: from.into(),
        to_currency: to.into(),
        rate,
        rate_date,
        path: path.into(),
    };
    if from == to {
        return Ok(quote(Decimal::ONE, date, "same"));
    }
    if let Some((r, d, inv)) = leg(c, from, to, date).await? {
        return Ok(quote(r, d, if inv { "inverse" } else { "direct" }));
    }
    let mut tried: Vec<&str> = Vec::new();
    for p in via.iter().copied().chain([PIVOT]) {
        if p == from || p == to || tried.contains(&p) {
            continue;
        }
        tried.push(p);
        let (Some((r1, d1, _)), Some((r2, d2, _))) =
            (leg(c, from, p, date).await?, leg(c, p, to, date).await?)
        else {
            continue;
        };
        let rate = r1
            .checked_mul(r2)
            .ok_or_else(|| bad("the rate is out of range"))?;
        return Ok(quote(rate, d1.min(d2), &format!("via {p}")));
    }
    Err(bad(format!(
        "no exchange rate from {from} to {to} on or before {date}; add one under Administration > Currencies, or enter the rate on the document"
    )))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Conversion {
    #[schema(value_type = String)]
    pub amount: Decimal,
    pub from_currency: String,
    pub to_currency: String,
    pub date: NaiveDate,
    #[schema(value_type = String)]
    pub rate: Decimal,
    pub rate_date: NaiveDate,
    pub path: String,
    /// `amount * rate`, rounded half away from zero to the minor units of `to_currency`.
    #[schema(value_type = String)]
    pub converted: Decimal,
}

/// `amount` from one currency into another at the rate of `date`, rounded once to the target's minor units.
pub async fn convert(
    c: &mut PgConnection,
    amount: Decimal,
    from: &str,
    to: &str,
    date: NaiveDate,
    via: &[&str],
) -> Result<Conversion, ApiError> {
    let (from, to) = (from.trim().to_uppercase(), to.trim().to_uppercase());
    get_currency(c, &from).await?;
    let target = get_currency(c, &to).await?;
    if amount.abs() >= Decimal::from(1_000_000_000_000_000_i64) {
        return Err(bad("the amount is too large"));
    }
    let q = lookup(c, &from, &to, date, via).await?;
    let converted = round_to(
        amount
            .checked_mul(q.rate)
            .ok_or_else(|| bad("the amount is too large"))?,
        target.minor_units as u32,
    );
    Ok(Conversion {
        amount,
        from_currency: from,
        to_currency: to,
        date,
        rate: q.rate,
        rate_date: q.rate_date,
        path: q.path,
        converted,
    })
}

// ---- Documents ----

/// The rate a new document takes: 1 document-currency unit in company base-currency units, rounded to the 10 places it is stored
/// with. `1` when the currency is the base (an explicit rate other than 1 is refused). Otherwise the user's `explicit` rate, or the
/// lookup at `date`. A missing rate is a 422, never a silent 1.
pub async fn document_rate(
    c: &mut PgConnection,
    company: Uuid,
    currency: &str,
    date: NaiveDate,
    explicit: Option<Decimal>,
) -> Result<Decimal, ApiError> {
    get_currency(c, currency).await?;
    let base = base_currency(c, company).await?;
    if currency == base {
        return match explicit {
            Some(r) if r != Decimal::ONE => Err(bad(format!(
                "the rate is 1 when the document is in the company's base currency ({base})"
            ))),
            _ => Ok(Decimal::ONE),
        };
    }
    let rate = match explicit {
        Some(r) => r,
        None => {
            lookup(c, currency, &base, date, &[base.as_str()])
                .await?
                .rate
        }
    };
    let rate = rate.round_dp_with_strategy(10, RoundingStrategy::MidpointAwayFromZero);
    if !valid_rate(rate) {
        return Err(bad(format!(
            "the exchange rate must be between {MIN_RATE} and {MAX_RATE}"
        )));
    }
    Ok(rate)
}

/// The amount in the base currency: `amount * rate`, rounded to the base currency's minor units.
pub fn to_base(amount: Decimal, rate: Decimal, base_minor_units: u32) -> Decimal {
    round_to(amount * rate, base_minor_units)
}

/// A posting needs a real rate: a foreign document at exactly 1 was never set (see ADR 0057), so it is refused (409).
pub fn check_postable_rate(currency: &str, base: &str, rate: Decimal) -> Result<(), ApiError> {
    if currency != base && rate == Decimal::ONE {
        return Err(ApiError::Conflict(format!(
            "set the exchange rate from {currency} to {base} before posting (it is still 1)"
        )));
    }
    Ok(())
}

/// Documents that carry an exchange rate.
#[derive(Debug, Clone, Copy, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DocKind {
    PurchaseOrder,
    Quotation,
    SalesOrder,
    CustomerInvoice,
    SupplierInvoice,
}

impl DocKind {
    fn table(self) -> &'static str {
        match self {
            Self::PurchaseOrder => "purchase_orders",
            Self::Quotation => "quotations",
            Self::SalesOrder => "sales_orders",
            Self::CustomerInvoice => "customer_invoices",
            Self::SupplierInvoice => "supplier_invoices",
        }
    }
    /// The permission that lets a person edit this kind of document.
    pub fn permission(self) -> &'static str {
        match self {
            Self::PurchaseOrder => "purchase_order.write",
            Self::Quotation => "quotation.write",
            Self::SalesOrder => "sales_order.write",
            Self::CustomerInvoice => "customer_invoice.write",
            Self::SupplierInvoice => "supplier_invoice.write",
        }
    }
}

/// Sets the rate of a draft document (the database refuses it for anything else). Audited.
pub async fn set_document_rate(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    kind: DocKind,
    id: Uuid,
    rate: Decimal,
) -> Result<Decimal, ApiError> {
    let t = kind.table();
    let row: Option<(String, String, Uuid)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT status, currency, company_id FROM {t} WHERE id = $1 FOR UPDATE"
    )))
    .bind(id)
    .fetch_optional(&mut *c)
    .await?;
    let (status, currency, company) = row.ok_or(ApiError::NotFound("document"))?;
    if status != "draft" {
        return Err(ApiError::Conflict(
            "the exchange rate can only be changed while the document is a draft".into(),
        ));
    }
    let rate = document_rate(c, company, &currency, Utc::now().date_naive(), Some(rate)).await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE {t} SET exchange_rate = $2 WHERE id = $1"
    )))
    .bind(id)
    .bind(rate)
    .execute(&mut *c)
    .await?;
    actor
        .record(
            c,
            "document.exchange_rate_set",
            t,
            id,
            json!({ "rate": rate.to_string(), "currency": currency }),
        )
        .await?;
    Ok(rate)
}

// ---- Settings (the opt-in daily fetch) ----

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct CurrencySettings {
    /// Whether the worker fetches the ECB daily reference rates for this organisation. Default false.
    pub auto_update: bool,
    pub last_attempt_at: Option<DateTime<Utc>>,
    pub last_success_at: Option<DateTime<Utc>>,
    /// `ok` or `error`; empty before the first attempt.
    pub last_status: Option<String>,
    pub last_message: Option<String>,
    /// The date of the rates the last good fetch stored.
    pub last_rate_date: Option<NaiveDate>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CurrencySettingsInput {
    pub auto_update: bool,
}

pub async fn get_settings(c: &mut PgConnection) -> Result<CurrencySettings, ApiError> {
    let s: Option<CurrencySettings> = sqlx::query_as(
        "SELECT auto_update, last_attempt_at, last_success_at, last_status, last_message, last_rate_date FROM currency_settings",
    )
    .fetch_optional(c)
    .await?;
    Ok(s.unwrap_or(CurrencySettings {
        auto_update: false,
        last_attempt_at: None,
        last_success_at: None,
        last_status: None,
        last_message: None,
        last_rate_date: None,
    }))
}

pub async fn set_auto_update(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    on: bool,
) -> Result<CurrencySettings, ApiError> {
    sqlx::query(
        "INSERT INTO currency_settings (tenant_id, auto_update, updated_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2)
         ON CONFLICT (tenant_id) DO UPDATE SET auto_update = $1, updated_by = $2, updated_at = now()",
    )
    .bind(on)
    .bind(actor.user_id)
    .execute(&mut *c)
    .await?;
    atlas_audit::record(
        c,
        atlas_audit::Entry {
            actor: Some(actor.user_id),
            action: "currency_settings.auto_update_set",
            entity_type: "currency_settings",
            entity_id: None,
            request_id: Some(actor.request_id),
            metadata: json!({ "auto_update": on }),
        },
    )
    .await?;
    get_settings(c).await
}
