//! Customers (ADR 0032): who the company sells to, with payment terms and an optional credit limit.
//! No custom fields yet (suppliers and products have them, ADR 0014).
use super::{bad, patch_text, valid_email, valid_phone};
use atlas_audit::Actor;
use atlas_errors::{validate, ApiError};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Customer {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    /// Days after invoicing that payment is due; 0-365.
    pub payment_terms_days: i32,
    /// Most the customer may owe in open undelivered orders; absent means no limit, 0 means no credit.
    #[serde(with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>)]
    pub credit_limit: Option<Decimal>,
    pub active: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct NewCustomer {
    /// Letters, digits, `.`, `_`, `-`; up to 20 characters; stored upper-case; unique per tenant.
    pub code: String,
    pub name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    /// Default 0.
    pub payment_terms_days: Option<i32>,
    /// 0 or more, at most 2 decimal places, as a string. Absent: no limit.
    #[serde(default, with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>)]
    pub credit_limit: Option<Decimal>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CustomerPatch {
    pub name: Option<String>,
    /// Absent: unchanged. Empty string: cleared.
    pub email: Option<String>,
    /// Absent: unchanged. Empty string: cleared.
    pub phone: Option<String>,
    pub payment_terms_days: Option<i32>,
    /// Absent: unchanged. Use `clear_credit_limit` to remove the limit.
    #[serde(default, with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>)]
    pub credit_limit: Option<Decimal>,
    pub clear_credit_limit: Option<bool>,
    pub active: Option<bool>,
}

#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct CustomerListParams {
    /// Matches code, name or email (case-insensitive).
    pub q: Option<String>,
    /// true for active only, false for inactive only; leave out for both.
    pub active: Option<bool>,
    /// 1-200, default 25.
    pub limit: Option<i64>,
    /// Default 0.
    pub offset: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CustomerPage {
    pub items: Vec<Customer>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

const SELECT: &str =
    "SELECT id, code, name, email, phone, payment_terms_days, credit_limit, active FROM customers";

fn terms(days: i32) -> Result<i32, ApiError> {
    if !(0..=365).contains(&days) {
        return Err(bad("payment terms must be 0-365 days"));
    }
    Ok(days)
}

fn limit(v: Decimal) -> Result<Decimal, ApiError> {
    if v < Decimal::ZERO
        || v >= Decimal::from(1_000_000_000_000_000_i64)
        || v.normalize().scale() > 2
    {
        return Err(bad(
            "credit limit must be 0 or more with at most 2 decimal places",
        ));
    }
    Ok(v)
}

pub async fn list(c: &mut PgConnection, p: &CustomerListParams) -> Result<CustomerPage, ApiError> {
    let (limit, offset) = (p.limit.unwrap_or(25), p.offset.unwrap_or(0));
    if !(1..=200).contains(&limit) || offset < 0 {
        return Err(bad("limit must be 1-200 and offset 0 or more"));
    }
    let pattern = validate::like_pattern(p.q.as_deref());
    let filter = "($1::text IS NULL OR code ILIKE $1 OR name ILIKE $1 OR email ILIKE $1) AND ($2::bool IS NULL OR active = $2)";
    let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM customers WHERE {filter}"
    )))
    .bind(&pattern)
    .bind(p.active)
    .fetch_one(&mut *c)
    .await?;
    let items = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SELECT} WHERE {filter} ORDER BY code LIMIT $3 OFFSET $4"
    )))
    .bind(&pattern)
    .bind(p.active)
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *c)
    .await?;
    Ok(CustomerPage {
        items,
        total,
        limit,
        offset,
    })
}

pub async fn get(c: &mut PgConnection, id: Uuid) -> Result<Customer, ApiError> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} WHERE id = $1")))
        .bind(id)
        .fetch_optional(c)
        .await?
        .ok_or(ApiError::NotFound("customer"))
}

pub async fn create(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: NewCustomer,
) -> Result<Customer, ApiError> {
    let code = validate::code(&input.code, "customer code", 20, true)?;
    let name = validate::name(&input.name, 200)?;
    let email = input.email.as_deref().map(valid_email).transpose()?;
    let phone = input.phone.as_deref().map(valid_phone).transpose()?;
    let days = terms(input.payment_terms_days.unwrap_or(0))?;
    let credit = input.credit_limit.map(limit).transpose()?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO customers (tenant_id, code, name, email, phone, payment_terms_days, credit_limit)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(&code)
    .bind(&name)
    .bind(&email)
    .bind(&phone)
    .bind(days)
    .bind(credit)
    .fetch_one(&mut *c)
    .await?;
    actor
        .record(
            c,
            "customer.created",
            "customer",
            id,
            json!({ "code": code, "name": name, "credit_limit": credit.map(|d| d.to_string()) }),
        )
        .await?;
    get(c, id).await
}

pub async fn update(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    patch: CustomerPatch,
) -> Result<Customer, ApiError> {
    let name = patch
        .name
        .as_deref()
        .map(|n| validate::name(n, 200))
        .transpose()?;
    let (set_email, email) = patch_text(patch.email.as_deref(), valid_email)?;
    let (set_phone, phone) = patch_text(patch.phone.as_deref(), valid_phone)?;
    let days = patch.payment_terms_days.map(terms).transpose()?;
    let credit = patch.credit_limit.map(limit).transpose()?;
    let clear = patch.clear_credit_limit.unwrap_or(false);
    if clear && credit.is_some() {
        return Err(bad("give a credit limit or clear it, not both"));
    }
    let updated: Option<Uuid> = sqlx::query_scalar(
        "UPDATE customers SET name = COALESCE($2, name),
           email = CASE WHEN $3 THEN $4 ELSE email END,
           phone = CASE WHEN $5 THEN $6 ELSE phone END,
           payment_terms_days = COALESCE($7, payment_terms_days),
           credit_limit = CASE WHEN $9 THEN NULL ELSE COALESCE($8, credit_limit) END,
           active = COALESCE($10, active), updated_at = now()
         WHERE id = $1 RETURNING id",
    )
    .bind(id)
    .bind(&name)
    .bind(set_email)
    .bind(&email)
    .bind(set_phone)
    .bind(&phone)
    .bind(days)
    .bind(credit)
    .bind(clear)
    .bind(patch.active)
    .fetch_optional(&mut *c)
    .await?;
    updated.ok_or(ApiError::NotFound("customer"))?;
    actor
        .record(
            c,
            "customer.updated",
            "customer",
            id,
            json!({ "name": name, "active": patch.active, "credit_limit": credit.map(|d| d.to_string()), "clear_credit_limit": clear, "payment_terms_days": days }),
        )
        .await?;
    get(c, id).await
}
