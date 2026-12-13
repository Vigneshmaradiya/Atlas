//! Quotations: an offer to a customer. draft -> sent -> accepted | rejected | expired. An accepted one becomes a sales order.
use crate::{
    check_refs, clean_header, insert_lines, validate_lines, ListParams, SalesLine, SalesLineInput,
};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

const STATUSES: [&str; 5] = ["draft", "sent", "accepted", "rejected", "expired"];

#[derive(Debug, Deserialize, ToSchema)]
pub struct QuotationInput {
    pub customer_id: Uuid,
    /// The warehouse the goods would ship from; fixes the company.
    pub warehouse_id: Uuid,
    /// 3-letter code from the catalogue; default is the company's base currency.
    pub currency: Option<String>,
    /// 1 unit of the quotation currency in base-currency units (ADR 0057); default: the stored rate on or before today.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    pub exchange_rate: Option<Decimal>,
    /// Last day the offer can be accepted.
    pub valid_until: Option<NaiveDate>,
    pub notes: Option<String>,
    pub lines: Vec<SalesLineInput>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct QuotationHeader {
    pub id: Uuid,
    pub number: String,
    /// draft, sent, accepted, rejected or expired.
    pub status: String,
    pub currency: String,
    pub base_currency: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub exchange_rate: Decimal,
    pub company_id: Uuid,
    pub customer_id: Uuid,
    pub customer_name: String,
    pub warehouse_id: Uuid,
    pub warehouse_code: String,
    pub quote_date: NaiveDate,
    pub valid_until: Option<NaiveDate>,
    pub notes: Option<String>,
    pub created_by: Uuid,
    /// The sales order made from this quotation, once there is one.
    pub sales_order_id: Option<Uuid>,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub total: Decimal,
    /// `total * exchange_rate` in the base currency, rounded to its minor units.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub base_total: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Quotation {
    #[serde(flatten)]
    pub header: QuotationHeader,
    pub lines: Vec<SalesLine>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct QuotationPage {
    pub items: Vec<QuotationHeader>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

macro_rules! select {
    () => {
        "SELECT q.id, q.number, q.status, q.currency, co.base_currency, q.exchange_rate, q.company_id, q.customer_id, cu.name AS customer_name,
                q.warehouse_id, w.code AS warehouse_code, q.quote_date, q.valid_until, q.notes, q.created_by,
                (SELECT so.id FROM sales_orders so WHERE so.quotation_id = q.id) AS sales_order_id,
                t.total, round(t.total * q.exchange_rate, bc.minor_units) AS base_total
           FROM quotations q
           JOIN companies co ON co.tenant_id = q.tenant_id AND co.id = q.company_id
           JOIN currencies bc ON bc.code = co.base_currency
           CROSS JOIN LATERAL (SELECT COALESCE(sum(l.line_total), 0) AS total FROM quotation_lines l WHERE l.quotation_id = q.id) t
           JOIN customers cu ON cu.tenant_id = q.tenant_id AND cu.id = q.customer_id
           JOIN warehouses w ON w.tenant_id = q.tenant_id AND w.id = q.warehouse_id"
    };
}

pub async fn create(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: QuotationInput,
) -> Result<Quotation, ApiError> {
    validate_lines(&input.lines)?;
    let (currency, notes) = clean_header(input.currency.as_deref(), input.notes.as_deref())?;
    let company = check_refs(c, input.customer_id, input.warehouse_id, &input.lines).await?;
    let (currency, rate) =
        crate::resolve_currency(c, company, currency, input.exchange_rate, None).await?;
    let number = atlas_inventory::next_number(c, company, "quotation", "QT").await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO quotations (tenant_id, number, company_id, customer_id, warehouse_id, currency, valid_until, notes, created_by, exchange_rate)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id",
    )
    .bind(&number)
    .bind(company)
    .bind(input.customer_id)
    .bind(input.warehouse_id)
    .bind(&currency)
    .bind(input.valid_until)
    .bind(&notes)
    .bind(actor.user_id)
    .bind(rate)
    .fetch_one(&mut *c)
    .await
    .map_err(date_error)?;
    insert_lines(
        c,
        "quotation_lines",
        "quotation_id",
        id,
        input.customer_id,
        &input.lines,
    )
    .await?;
    actor
        .record(
            c,
            "quotation.created",
            "quotation",
            id,
            json!({ "number": number, "lines": input.lines.len() }),
        )
        .await?;
    get(c, id).await
}

/// The only CHECK a caller can trip on the header is `valid_until >= quote_date`.
fn date_error(e: sqlx::Error) -> ApiError {
    match &e {
        sqlx::Error::Database(d) if d.constraint() == Some("quotations_check") => {
            ApiError::Validation("valid until cannot be before today".into())
        }
        _ => e.into(),
    }
}

pub async fn get(c: &mut PgConnection, id: Uuid) -> Result<Quotation, ApiError> {
    let header: QuotationHeader = sqlx::query_as(concat!(select!(), " WHERE q.id = $1"))
        .bind(id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(ApiError::NotFound("quotation"))?;
    let lines = sqlx::query_as(
        "SELECT l.id, l.line_no, l.product_id, p.sku, p.name AS product_name, u.code AS unit_code,
                l.quantity, l.unit_price, l.line_total, l.tax_code_id, l.tax_group_id, l.tax_inclusive, l.tax_amount, 0::numeric AS delivered_quantity
           FROM quotation_lines l
           JOIN products p ON p.tenant_id = l.tenant_id AND p.id = l.product_id
           JOIN units_of_measure u ON u.tenant_id = p.tenant_id AND u.id = p.uom_id
          WHERE l.quotation_id = $1 ORDER BY l.line_no",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    Ok(Quotation { header, lines })
}

pub async fn list(c: &mut PgConnection, p: &ListParams) -> Result<QuotationPage, ApiError> {
    let (pattern, limit, offset) = p.args(&STATUSES)?;
    let filter = "($1::text IS NULL OR q.number ILIKE $1 OR cu.name ILIKE $1) AND ($2::text IS NULL OR q.status = $2)";
    let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM quotations q JOIN customers cu ON cu.tenant_id = q.tenant_id AND cu.id = q.customer_id WHERE {filter}"
    )))
    .bind(&pattern)
    .bind(&p.status)
    .fetch_one(&mut *c)
    .await?;
    let items = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{} WHERE {filter} ORDER BY q.created_at DESC, q.number DESC LIMIT $3 OFFSET $4",
        select!()
    )))
    .bind(&pattern)
    .bind(&p.status)
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *c)
    .await?;
    Ok(QuotationPage {
        items,
        total,
        limit,
        offset,
    })
}

/// Locks the row and returns its status.
async fn lock(c: &mut PgConnection, id: Uuid) -> Result<String, ApiError> {
    sqlx::query_scalar("SELECT status FROM quotations WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(c)
        .await?
        .ok_or(ApiError::NotFound("quotation"))
}

/// Replaces a draft's header and lines.
pub async fn update_draft(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    input: QuotationInput,
) -> Result<Quotation, ApiError> {
    validate_lines(&input.lines)?;
    let (currency, notes) = clean_header(input.currency.as_deref(), input.notes.as_deref())?;
    let status = lock(c, id).await?;
    if status != "draft" {
        return Err(ApiError::Conflict(format!(
            "a quotation in status {status} cannot be edited"
        )));
    }
    let company = check_refs(c, input.customer_id, input.warehouse_id, &input.lines).await?;
    let current: Uuid = sqlx::query_scalar("SELECT company_id FROM quotations WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *c)
        .await?;
    if current != company {
        return Err(ApiError::Validation(
            "the warehouse must belong to the quotation's company".into(),
        ));
    }
    let stored: (String, Decimal) =
        sqlx::query_as("SELECT currency, exchange_rate FROM quotations WHERE id = $1")
            .bind(id)
            .fetch_one(&mut *c)
            .await?;
    let (currency, rate) =
        crate::resolve_currency(c, company, currency, input.exchange_rate, Some(stored)).await?;
    sqlx::query("DELETE FROM quotation_lines WHERE quotation_id = $1")
        .bind(id)
        .execute(&mut *c)
        .await?;
    sqlx::query(
        "UPDATE quotations SET customer_id = $2, warehouse_id = $3, currency = $4, valid_until = $5, notes = $6, exchange_rate = $7, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(input.customer_id)
    .bind(input.warehouse_id)
    .bind(&currency)
    .bind(input.valid_until)
    .bind(&notes)
    .bind(rate)
    .execute(&mut *c)
    .await
    .map_err(date_error)?;
    insert_lines(
        c,
        "quotation_lines",
        "quotation_id",
        id,
        input.customer_id,
        &input.lines,
    )
    .await?;
    actor
        .record(
            c,
            "quotation.updated",
            "quotation",
            id,
            json!({ "lines": input.lines.len() }),
        )
        .await?;
    get(c, id).await
}

/// Moves a quotation along one allowed edge. Accepting an offer past its date is refused.
async fn transition(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    from: &str,
    to: &str,
) -> Result<Quotation, ApiError> {
    let status = lock(c, id).await?;
    if status != from {
        return Err(ApiError::Conflict(format!(
            "a quotation in status {status} cannot be {to}"
        )));
    }
    if to == "accepted" {
        let lapsed: bool = sqlx::query_scalar(
            "SELECT COALESCE(valid_until < current_date, false) FROM quotations WHERE id = $1",
        )
        .bind(id)
        .fetch_one(&mut *c)
        .await?;
        if lapsed {
            return Err(ApiError::Conflict(
                "this quotation is past its valid-until date; mark it expired".into(),
            ));
        }
    }
    sqlx::query("UPDATE quotations SET status = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(to)
        .execute(&mut *c)
        .await?;
    actor
        .record(c, &format!("quotation.{to}"), "quotation", id, json!({}))
        .await?;
    get(c, id).await
}

pub async fn send(c: &mut PgConnection, a: &Actor<'_>, id: Uuid) -> Result<Quotation, ApiError> {
    transition(c, a, id, "draft", "sent").await
}
pub async fn accept(c: &mut PgConnection, a: &Actor<'_>, id: Uuid) -> Result<Quotation, ApiError> {
    transition(c, a, id, "sent", "accepted").await
}
pub async fn reject(c: &mut PgConnection, a: &Actor<'_>, id: Uuid) -> Result<Quotation, ApiError> {
    transition(c, a, id, "sent", "rejected").await
}
pub async fn expire(c: &mut PgConnection, a: &Actor<'_>, id: Uuid) -> Result<Quotation, ApiError> {
    transition(c, a, id, "sent", "expired").await
}
