//! The opt-in fetch of the ECB euro reference rates through Frankfurter (ADR 0030): DAILY reference data, published on ECB working
//! days, not real-time quotes. The network part never touches the database (so no transaction waits on a slow server) and
//! every failure is a value: a bad payload or a dead server records a visible "error" status and nothing else.
use crate::{valid_rate, PIVOT};
use atlas_audit::{record_as, ActorKind, Entry};
use atlas_errors::ApiError;
use chrono::{NaiveDate, Utc};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::Serialize;
use serde_json::json;
use sqlx::PgConnection;
use std::{str::FromStr, time::Duration};
use utoipa::ToSchema;

/// Where the rates come from unless the operator sets `ATLAS_RATES_URL` (a mirror). Operator configuration, not user input.
pub const DEFAULT_URL: &str = "https://api.frankfurter.dev/v1/latest?base=EUR";
/// A response is about 1 KiB; anything near this is not the feed.
const MAX_BYTES: usize = 64 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const TIMEOUT: Duration = Duration::from_secs(15);

pub fn url_from_env() -> String {
    std::env::var("ATLAS_RATES_URL")
        .ok()
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_URL.into())
}

/// The rates of one publication date: 1 EUR in each currency.
#[derive(Debug, Clone, PartialEq)]
pub struct Parsed {
    pub date: NaiveDate,
    pub rates: Vec<(String, Decimal)>,
}

/// Reads a Frankfurter `latest` payload and validates every number. One bad value rejects the whole payload. Numbers are
/// taken from their JSON text (never through arithmetic on binary floats), so `0.83505` stays `0.83505`.
pub fn parse(body: &str) -> Result<Parsed, String> {
    let v: serde_json::Value = serde_json::from_str(body)
        .map_err(|_| "the rate service did not answer with JSON".to_string())?;
    if v.get("base").and_then(|b| b.as_str()) != Some(PIVOT) {
        return Err(format!("the rate service did not answer with base {PIVOT}"));
    }
    let date: NaiveDate = v
        .get("date")
        .and_then(|d| d.as_str())
        .and_then(|d| d.parse().ok())
        .ok_or("the rate service sent no valid date")?;
    let min: NaiveDate = NaiveDate::from_ymd_opt(1999, 1, 1).unwrap_or(date);
    if date < min || date > Utc::now().date_naive().succ_opt().unwrap_or(date) {
        return Err(format!(
            "the rate service sent an implausible date ({date})"
        ));
    }
    let map = v
        .get("rates")
        .and_then(|r| r.as_object())
        .ok_or("the rate service sent no rates")?;
    if map.is_empty() || map.len() > 200 {
        return Err("the rate service sent an unexpected number of rates".into());
    }
    let mut rates = Vec::with_capacity(map.len());
    for (code, n) in map {
        if code.len() != 3 || !code.bytes().all(|b| b.is_ascii_uppercase()) || code == PIVOT {
            return Err(format!(
                "the rate service sent a bad currency code ({code})"
            ));
        }
        let serde_json::Value::Number(n) = n else {
            return Err(format!("the rate for {code} is not a number"));
        };
        let text = n.to_string();
        let r = Decimal::from_str(&text)
            .or_else(|_| Decimal::from_scientific(&text))
            .map_err(|_| format!("the rate for {code} is not a number"))?;
        if !valid_rate(r) {
            return Err(format!("the rate for {code} is out of range ({r})"));
        }
        rates.push((
            code.clone(),
            r.round_dp_with_strategy(10, RoundingStrategy::MidpointAwayFromZero),
        ));
    }
    rates.sort();
    Ok(Parsed { date, rates })
}

/// One GET with timeouts, no redirect and a size cap. Never panics; the error text is safe to show.
pub async fn fetch(url: &str) -> Result<Parsed, String> {
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(TIMEOUT)
        .user_agent("Atlas-Rates/1")
        .build()
        .map_err(|_| "could not prepare the request".to_string())?;
    let mut res = client.get(url).send().await.map_err(|e| {
        if e.is_timeout() {
            "the rate service timed out".to_string()
        } else {
            "could not reach the rate service".to_string()
        }
    })?;
    if !res.status().is_success() {
        return Err(format!(
            "the rate service answered {}",
            res.status().as_u16()
        ));
    }
    let mut body: Vec<u8> = Vec::new();
    while let Some(chunk) = res
        .chunk()
        .await
        .map_err(|_| "the rate service stopped answering".to_string())?
    {
        if body.len() + chunk.len() > MAX_BYTES {
            return Err("the rate service answer is too large".into());
        }
        body.extend_from_slice(&chunk);
    }
    parse(
        std::str::from_utf8(&body)
            .map_err(|_| "the rate service answer is not text".to_string())?,
    )
}

#[derive(Debug, Serialize, ToSchema)]
pub struct FetchOutcome {
    /// `ok` or `error`.
    pub status: String,
    pub message: String,
    pub rate_date: Option<NaiveDate>,
    /// How many new rate rows were stored (rates already stored are skipped).
    pub stored: u32,
}

/// Stores a fetched payload, or records why there is none, in the organisation's own transaction. Either way the settings row
/// shows the result. `by` is the person who pressed "Fetch now"; the worker passes None (a system action).
pub async fn apply(
    c: &mut PgConnection,
    by: Option<(uuid::Uuid, &str)>,
    result: Result<Parsed, String>,
) -> Result<FetchOutcome, ApiError> {
    let kind = if by.is_some() {
        ActorKind::Human
    } else {
        ActorKind::System
    };
    let (actor, request_id) = (by.map(|b| b.0), by.map(|b| b.1));
    let outcome = match result {
        Err(message) => FetchOutcome {
            status: "error".into(),
            message,
            rate_date: None,
            stored: 0,
        },
        Ok(p) => {
            let known: Vec<String> =
                sqlx::query_scalar("SELECT code FROM currencies WHERE code = ANY($1)")
                    .bind(p.rates.iter().map(|r| r.0.clone()).collect::<Vec<_>>())
                    .fetch_all(&mut *c)
                    .await?;
            let mut stored = 0u32;
            for (code, rate) in p.rates.iter().filter(|r| known.contains(&r.0)) {
                let latest: Option<Decimal> = sqlx::query_scalar(
                    "SELECT rate FROM exchange_rates WHERE from_currency = $1 AND to_currency = $2 AND rate_date = $3
                      ORDER BY created_at DESC, id DESC LIMIT 1",
                )
                .bind(PIVOT)
                .bind(code)
                .bind(p.date)
                .fetch_optional(&mut *c)
                .await?;
                if latest == Some(*rate) {
                    continue;
                }
                sqlx::query(
                    "INSERT INTO exchange_rates (tenant_id, from_currency, to_currency, rate, rate_date, source, created_by)
                     VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, 'ecb', NULL)",
                )
                .bind(PIVOT)
                .bind(code)
                .bind(rate)
                .bind(p.date)
                .execute(&mut *c)
                .await?;
                stored += 1;
            }
            FetchOutcome {
                status: "ok".into(),
                message: format!(
                    "{stored} new rates for {} (daily reference rates, updated on ECB working days)",
                    p.date
                ),
                rate_date: Some(p.date),
                stored,
            }
        }
    };
    sqlx::query(
        "INSERT INTO currency_settings (tenant_id, last_attempt_at, last_status, last_message, last_success_at, last_rate_date)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, now(), $1, $2, CASE WHEN $1 = 'ok' THEN now() END, $3)
         ON CONFLICT (tenant_id) DO UPDATE SET last_attempt_at = now(), last_status = $1, last_message = $2,
           last_success_at = CASE WHEN $1 = 'ok' THEN now() ELSE currency_settings.last_success_at END,
           last_rate_date = CASE WHEN $1 = 'ok' THEN $3 ELSE currency_settings.last_rate_date END",
    )
    .bind(&outcome.status)
    .bind(outcome.message.chars().take(500).collect::<String>())
    .bind(outcome.rate_date)
    .execute(&mut *c)
    .await?;
    record_as(
        c,
        kind,
        Entry {
            actor,
            action: "exchange_rate.fetched",
            entity_type: "currency_settings",
            entity_id: None,
            request_id,
            metadata: json!({ "status": outcome.status, "stored": outcome.stored, "rate_date": outcome.rate_date, "message": outcome.message }),
        },
    )
    .await?;
    Ok(outcome)
}

/// Whether the worker should fetch for this organisation now: opted in and no successful fetch yet today (UTC).
pub async fn due(c: &mut PgConnection, today: NaiveDate) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE((SELECT auto_update AND (last_success_at IS NULL OR (last_success_at AT TIME ZONE 'UTC')::date < $1)
                            FROM currency_settings), false)",
    )
    .bind(today)
    .fetch_one(c)
    .await?)
}
