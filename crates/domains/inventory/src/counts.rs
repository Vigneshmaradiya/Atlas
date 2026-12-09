//! Stock counts (ADR 0023): count a warehouse, then post each variance as an adjustment movement.
use crate::{next_number, post, Posting};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

const MAX_LINES: usize = 500;
const STATUSES: [&str; 3] = ["open", "posted", "cancelled"];

fn bad(m: impl Into<String>) -> ApiError {
    ApiError::Validation(m.into())
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct OpenCount {
    pub warehouse_id: Uuid,
    /// Why it is being counted (cycle count, damage, found stock...). Up to 500 characters.
    pub reason: Option<String>,
    /// The products to count. Empty or missing: every product that has stock in the warehouse.
    pub product_ids: Option<Vec<Uuid>>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CountedLine {
    pub line_id: Uuid,
    /// What was found on the shelf: 0 or more, at most 4 decimal places. Null clears it.
    #[serde(default, with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>, example = "12.5")]
    pub counted_quantity: Option<Decimal>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CountUpdate {
    #[serde(default)]
    pub counts: Vec<CountedLine>,
    /// Lines to take out of this count (not worth counting).
    #[serde(default)]
    pub remove: Vec<Uuid>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct CountHeader {
    pub id: Uuid,
    pub number: String,
    /// open, posted or cancelled.
    pub status: String,
    pub company_id: Uuid,
    pub company_name: String,
    pub warehouse_id: Uuid,
    pub warehouse_code: String,
    pub reason: Option<String>,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub posted_by: Option<Uuid>,
    pub posted_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct CountLine {
    pub id: Uuid,
    pub line_no: i32,
    pub product_id: Uuid,
    pub sku: String,
    pub product_name: String,
    pub unit_code: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub expected_quantity: Decimal,
    #[serde(with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>)]
    pub counted_quantity: Option<Decimal>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Count {
    #[serde(flatten)]
    pub header: CountHeader,
    pub lines: Vec<CountLine>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct CountSummary {
    pub id: Uuid,
    pub number: String,
    pub status: String,
    pub company_name: String,
    pub warehouse_code: String,
    pub created_at: DateTime<Utc>,
    pub line_count: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CountPage {
    pub items: Vec<CountSummary>,
    /// All counts matching the filters, ignoring paging.
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListParams {
    /// Matches the number (case-insensitive).
    pub q: Option<String>,
    /// open, posted or cancelled.
    pub status: Option<String>,
    /// 1-200, default 25.
    pub limit: Option<i64>,
    /// Default 0.
    pub offset: Option<i64>,
}

fn clean_reason(r: &Option<String>) -> Result<Option<String>, ApiError> {
    let r = r.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if r.is_some_and(|s| s.chars().count() > 500) {
        return Err(bad("reason is at most 500 characters"));
    }
    Ok(r.map(str::to_owned))
}

/// Opens a count: freezes what the books say for each product in the warehouse.
pub async fn open(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: OpenCount,
) -> Result<Count, ApiError> {
    let reason = clean_reason(&input.reason)?;
    let wh: Option<(Uuid, bool)> =
        sqlx::query_as("SELECT company_id, active FROM warehouses WHERE id = $1")
            .bind(input.warehouse_id)
            .fetch_optional(&mut *c)
            .await?;
    let company = match wh {
        None => return Err(bad("warehouse does not exist")),
        Some((_, false)) => return Err(bad("warehouse is inactive")),
        Some((company, true)) => company,
    };
    let asked = input.product_ids.unwrap_or_default();
    // (product, expected): the asked products (stock or none), else everything with stock there.
    let rows: Vec<(Uuid, Decimal)> = if asked.is_empty() {
        sqlx::query_as("SELECT product_id, quantity FROM stock_balances WHERE warehouse_id = $1 AND quantity > 0 ORDER BY product_id")
            .bind(input.warehouse_id)
            .fetch_all(&mut *c)
            .await?
    } else {
        let mut ids = asked.clone();
        ids.sort();
        ids.dedup();
        if ids.len() != asked.len() {
            return Err(bad("a product is listed twice"));
        }
        let ok: i64 =
            sqlx::query_scalar("SELECT count(*) FROM products WHERE id = ANY($1) AND active")
                .bind(&ids)
                .fetch_one(&mut *c)
                .await?;
        if ok as usize != ids.len() {
            return Err(bad("one or more products do not exist or are inactive"));
        }
        sqlx::query_as(
            "SELECT p.id, COALESCE(b.quantity, 0) FROM products p
               LEFT JOIN stock_balances b ON b.tenant_id = p.tenant_id AND b.product_id = p.id AND b.warehouse_id = $2
              WHERE p.id = ANY($1) ORDER BY p.id",
        )
        .bind(&ids)
        .bind(input.warehouse_id)
        .fetch_all(&mut *c)
        .await?
    };
    if rows.is_empty() {
        return Err(bad(
            "nothing to count: the warehouse holds no stock; name the products to count",
        ));
    }
    if rows.len() > MAX_LINES {
        return Err(bad(format!(
            "a count has at most {MAX_LINES} lines; name the products to count"
        )));
    }
    let number = next_number(c, company, "stock_count", "SC").await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO stock_counts (tenant_id, number, company_id, warehouse_id, reason, created_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(&number)
    .bind(company)
    .bind(input.warehouse_id)
    .bind(&reason)
    .bind(actor.user_id)
    .fetch_one(&mut *c)
    .await?;
    for (i, (product, expected)) in rows.iter().enumerate() {
        sqlx::query(
            "INSERT INTO stock_count_lines (tenant_id, count_id, line_no, product_id, expected_quantity)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4)",
        )
        .bind(id)
        .bind(i as i32 + 1)
        .bind(product)
        .bind(expected)
        .execute(&mut *c)
        .await?;
    }
    actor
        .record(
            c,
            "stock_count.opened",
            "stock_count",
            id,
            json!({ "number": number, "lines": rows.len() }),
        )
        .await?;
    get(c, id).await
}

pub async fn get(c: &mut PgConnection, id: Uuid) -> Result<Count, ApiError> {
    let header: CountHeader = sqlx::query_as(
        "SELECT s.id, s.number, s.status, s.company_id, co.name AS company_name, s.warehouse_id, w.code AS warehouse_code,
                s.reason, s.created_by, s.created_at, s.posted_by, s.posted_at
           FROM stock_counts s
           JOIN companies co ON co.tenant_id = s.tenant_id AND co.id = s.company_id
           JOIN warehouses w ON w.tenant_id = s.tenant_id AND w.id = s.warehouse_id
          WHERE s.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or(ApiError::NotFound("stock count"))?;
    let lines: Vec<CountLine> = sqlx::query_as(
        "SELECT l.id, l.line_no, l.product_id, p.sku, p.name AS product_name, u.code AS unit_code, l.expected_quantity, l.counted_quantity
           FROM stock_count_lines l
           JOIN products p ON p.tenant_id = l.tenant_id AND p.id = l.product_id
           JOIN units_of_measure u ON u.tenant_id = p.tenant_id AND u.id = p.uom_id
          WHERE l.count_id = $1 ORDER BY l.line_no",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    Ok(Count { header, lines })
}

pub async fn list(c: &mut PgConnection, p: &ListParams) -> Result<CountPage, ApiError> {
    let limit = p.limit.unwrap_or(25);
    let offset = p.offset.unwrap_or(0);
    if !(1..=200).contains(&limit) || offset < 0 {
        return Err(bad("limit must be 1-200 and offset 0 or more"));
    }
    if p.status.as_deref().is_some_and(|s| !STATUSES.contains(&s)) {
        return Err(bad("unknown status"));
    }
    let pattern = atlas_errors::validate::like_pattern(p.q.as_deref());
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM stock_counts s WHERE ($1::text IS NULL OR s.number ILIKE $1) AND ($2::text IS NULL OR s.status = $2)",
    )
    .bind(&pattern)
    .bind(&p.status)
    .fetch_one(&mut *c)
    .await?;
    let items = sqlx::query_as(
        "SELECT s.id, s.number, s.status, co.name AS company_name, w.code AS warehouse_code, s.created_at,
                (SELECT count(*) FROM stock_count_lines l WHERE l.count_id = s.id) AS line_count
           FROM stock_counts s
           JOIN companies co ON co.tenant_id = s.tenant_id AND co.id = s.company_id
           JOIN warehouses w ON w.tenant_id = s.tenant_id AND w.id = s.warehouse_id
          WHERE ($1::text IS NULL OR s.number ILIKE $1) AND ($2::text IS NULL OR s.status = $2)
          ORDER BY s.created_at DESC, s.number DESC LIMIT $3 OFFSET $4",
    )
    .bind(&pattern)
    .bind(&p.status)
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *c)
    .await?;
    Ok(CountPage {
        items,
        total,
        limit,
        offset,
    })
}

/// Locks the row and returns (status, creator).
async fn lock(c: &mut PgConnection, id: Uuid) -> Result<(String, Uuid), ApiError> {
    sqlx::query_as("SELECT status, created_by FROM stock_counts WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(c)
        .await?
        .ok_or(ApiError::NotFound("stock count"))
}

fn not_open(action: &str, status: &str) -> ApiError {
    ApiError::Conflict(format!("a count in status {status} cannot be {action}"))
}

/// Writes the counted quantities and removes lines, while the count is open.
pub async fn update(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    input: CountUpdate,
) -> Result<Count, ApiError> {
    let limit = Decimal::from(1_000_000_000_000_i64);
    for l in &input.counts {
        if let Some(q) = l.counted_quantity {
            if q < Decimal::ZERO || q >= limit || q.normalize().scale() > 4 {
                return Err(bad(
                    "a counted quantity is 0 or more with at most 4 decimal places",
                ));
            }
        }
    }
    let (status, _) = lock(c, id).await?;
    if status != "open" {
        return Err(not_open("edited", &status));
    }
    for l in &input.counts {
        let n = sqlx::query(
            "UPDATE stock_count_lines SET counted_quantity = $3 WHERE id = $1 AND count_id = $2",
        )
        .bind(l.line_id)
        .bind(id)
        .bind(l.counted_quantity)
        .execute(&mut *c)
        .await?
        .rows_affected();
        if n == 0 {
            return Err(bad("a line is not on this count"));
        }
    }
    for line in &input.remove {
        let n = sqlx::query("DELETE FROM stock_count_lines WHERE id = $1 AND count_id = $2")
            .bind(line)
            .bind(id)
            .execute(&mut *c)
            .await?
            .rows_affected();
        if n == 0 {
            return Err(bad("a line is not on this count"));
        }
    }
    actor
        .record(
            c,
            "stock_count.updated",
            "stock_count",
            id,
            json!({ "counted": input.counts.len(), "removed": input.remove.len() }),
        )
        .await?;
    get(c, id).await
}

/// open -> posted: applies each variance (counted - expected) as an adjustment on top of the stock that is there now.
/// Someone other than the person who opened it posts it; every line must be counted.
pub async fn post_count(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
) -> Result<Count, ApiError> {
    let (status, creator) = lock(c, id).await?;
    if status != "open" {
        return Err(not_open("posted", &status));
    }
    if creator == actor.user_id {
        return Err(ApiError::Conflict(
            "segregation of duties: you cannot post a count you opened".into(),
        ));
    }
    let count = get(c, id).await?;
    if count.lines.is_empty() {
        return Err(ApiError::Conflict("the count has no lines".into()));
    }
    if let Some(l) = count.lines.iter().find(|l| l.counted_quantity.is_none()) {
        return Err(ApiError::Conflict(format!(
            "line {} ({}) has not been counted; count it or remove it",
            l.line_no, l.sku
        )));
    }
    let mut variances = Vec::new();
    for l in &count.lines {
        let v = l.counted_quantity.unwrap_or_default() - l.expected_quantity;
        if !v.is_zero() {
            variances.push((l.product_id, v));
        }
    }
    // A fixed order, like transfers, so concurrent postings take balance locks the same way round.
    variances.sort_by_key(|v| v.0);
    for (product_id, quantity) in &variances {
        post(
            c,
            &Posting {
                product_id: *product_id,
                warehouse_id: count.header.warehouse_id,
                quantity: *quantity,
                movement_type: "adjustment",
                source_type: "stock_count",
                source_id: id,
                created_by: actor.user_id,
            },
        )
        .await
        .map_err(|e| match e {
            ApiError::Conflict(_) => ApiError::Conflict("a variance would take stock below zero; stock has moved since the count opened, so open a new count".into()),
            other => other,
        })?;
    }
    sqlx::query("UPDATE stock_counts SET status = 'posted', posted_by = $2, posted_at = now() WHERE id = $1")
        .bind(id)
        .bind(actor.user_id)
        .execute(&mut *c)
        .await?;
    actor
        .record(
            c,
            "stock_count.posted",
            "stock_count",
            id,
            json!({ "variances": variances.len() }),
        )
        .await?;
    get(c, id).await
}

/// open -> cancelled. Nothing was posted, so nothing is undone.
pub async fn cancel(c: &mut PgConnection, actor: &Actor<'_>, id: Uuid) -> Result<Count, ApiError> {
    let (status, _) = lock(c, id).await?;
    if status != "open" {
        return Err(not_open("cancelled", &status));
    }
    sqlx::query("UPDATE stock_counts SET status = 'cancelled' WHERE id = $1")
        .bind(id)
        .execute(&mut *c)
        .await?;
    actor
        .record(c, "stock_count.cancelled", "stock_count", id, json!({}))
        .await?;
    get(c, id).await
}
