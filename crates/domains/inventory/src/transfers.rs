//! Stock transfers (ADR 0022): a posted, immutable document that moves stock between two warehouses of one company.
use crate::{next_number, post_valued, Cost, Posting};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

const MAX_LINES: usize = 200;

fn bad(m: impl Into<String>) -> ApiError {
    ApiError::Validation(m.into())
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TransferLineInput {
    pub product_id: Uuid,
    /// Greater than 0, at most 4 decimal places, in the product's own unit. A string, e.g. `"12.5"`.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "12.5")]
    pub quantity: Decimal,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TransferInput {
    pub from_warehouse_id: Uuid,
    pub to_warehouse_id: Uuid,
    pub notes: Option<String>,
    /// 1-200 lines, one per product.
    pub lines: Vec<TransferLineInput>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct TransferHeader {
    pub id: Uuid,
    pub number: String,
    pub company_id: Uuid,
    pub company_name: String,
    pub from_warehouse_id: Uuid,
    pub from_warehouse_code: String,
    pub to_warehouse_id: Uuid,
    pub to_warehouse_code: String,
    pub notes: Option<String>,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct TransferLine {
    pub line_no: i32,
    pub product_id: Uuid,
    pub sku: String,
    pub product_name: String,
    pub unit_code: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub quantity: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Transfer {
    #[serde(flatten)]
    pub header: TransferHeader,
    pub lines: Vec<TransferLine>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct TransferSummary {
    pub id: Uuid,
    pub number: String,
    pub company_name: String,
    pub from_warehouse_code: String,
    pub to_warehouse_code: String,
    pub created_at: DateTime<Utc>,
    pub line_count: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TransferPage {
    pub items: Vec<TransferSummary>,
    /// All transfers matching the filters, ignoring paging.
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListParams {
    /// Matches the number (case-insensitive).
    pub q: Option<String>,
    /// 1-200, default 25.
    pub limit: Option<i64>,
    /// Default 0.
    pub offset: Option<i64>,
}

fn check(input: &TransferInput) -> Result<Option<String>, ApiError> {
    if input.from_warehouse_id == input.to_warehouse_id {
        return Err(bad("the two warehouses must differ"));
    }
    if input.lines.is_empty() || input.lines.len() > MAX_LINES {
        return Err(bad(format!("a transfer needs 1-{MAX_LINES} lines")));
    }
    let limit = Decimal::from(1_000_000_000_000_i64);
    let mut seen = std::collections::HashSet::new();
    for (i, l) in input.lines.iter().enumerate() {
        let n = i + 1;
        if l.quantity <= Decimal::ZERO || l.quantity >= limit {
            return Err(bad(format!("line {n}: quantity must be greater than 0")));
        }
        if l.quantity.normalize().scale() > 4 {
            return Err(bad(format!("line {n}: at most 4 decimal places")));
        }
        if !seen.insert(l.product_id) {
            return Err(bad(format!("line {n}: product appears twice")));
        }
    }
    let notes = input
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if notes.is_some_and(|s| s.chars().count() > 1000) {
        return Err(bad("notes must be at most 1000 characters"));
    }
    Ok(notes.map(str::to_owned))
}

/// Both warehouses must exist, be active and belong to one company (RLS hides other tenants'); returns that company.
async fn company_of(c: &mut PgConnection, from: Uuid, to: Uuid) -> Result<Uuid, ApiError> {
    let rows: Vec<(Uuid, Uuid, bool)> =
        sqlx::query_as("SELECT id, company_id, active FROM warehouses WHERE id = ANY($1)")
            .bind(vec![from, to])
            .fetch_all(&mut *c)
            .await?;
    if rows.len() != 2 {
        return Err(bad("a warehouse does not exist"));
    }
    if rows.iter().any(|r| !r.2) {
        return Err(bad("a warehouse is inactive"));
    }
    if rows[0].1 != rows[1].1 {
        return Err(bad("both warehouses must belong to the same company"));
    }
    Ok(rows[0].1)
}

/// Posts the transfer: a document, a minus and a plus movement per line, an audit entry; all or nothing.
pub async fn create(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: TransferInput,
) -> Result<Transfer, ApiError> {
    let notes = check(&input)?;
    let company = company_of(c, input.from_warehouse_id, input.to_warehouse_id).await?;
    let ids: Vec<Uuid> = input.lines.iter().map(|l| l.product_id).collect();
    let ok: i64 = sqlx::query_scalar("SELECT count(*) FROM products WHERE id = ANY($1) AND active")
        .bind(&ids)
        .fetch_one(&mut *c)
        .await?;
    if ok as usize != ids.len() {
        return Err(bad("one or more products do not exist or are inactive"));
    }
    let number = next_number(c, company, "stock_transfer", "ST").await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO stock_transfers (tenant_id, number, company_id, from_warehouse_id, to_warehouse_id, notes, created_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(&number)
    .bind(company)
    .bind(input.from_warehouse_id)
    .bind(input.to_warehouse_id)
    .bind(&notes)
    .bind(actor.user_id)
    .fetch_one(&mut *c)
    .await?;
    let mut postings = Vec::with_capacity(input.lines.len() * 2);
    for (i, l) in input.lines.iter().enumerate() {
        sqlx::query(
            "INSERT INTO stock_transfer_lines (tenant_id, transfer_id, line_no, product_id, quantity)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4)",
        )
        .bind(id)
        .bind(i as i32 + 1)
        .bind(l.product_id)
        .bind(l.quantity)
        .execute(&mut *c)
        .await?;
        postings.push((l.product_id, input.from_warehouse_id, -l.quantity, i));
        postings.push((l.product_id, input.to_warehouse_id, l.quantity, i));
    }
    // A fixed order, so two opposite transfers take their balance-row locks in the same order and never deadlock.
    postings.sort_by_key(|p| (p.0, p.1, p.3));
    // Lock the balances in that order, then value each line once at the source average. Both legs of a line carry exactly
    // that value, so the company's stock value does not move (ADR 0041). Running totals keep repeated products exact.
    let mut source: std::collections::HashMap<Uuid, (Decimal, Decimal)> = Default::default();
    for (product_id, warehouse_id, ..) in &postings {
        let row: Option<(Decimal, Decimal)> = sqlx::query_as(
            "SELECT quantity, value FROM stock_balances WHERE product_id = $1 AND warehouse_id = $2 FOR UPDATE",
        )
        .bind(product_id)
        .bind(warehouse_id)
        .fetch_optional(&mut *c)
        .await?;
        if *warehouse_id == input.from_warehouse_id {
            source.insert(*product_id, row.unwrap_or_default());
        }
    }
    let mut line_value = vec![Decimal::ZERO; input.lines.len()];
    for (i, l) in input.lines.iter().enumerate() {
        let (rq, rv) = source.entry(l.product_id).or_default();
        let v = if l.quantity >= *rq {
            *rv
        } else {
            (l.quantity * *rv / *rq)
                .round_dp_with_strategy(2, rust_decimal::RoundingStrategy::MidpointAwayFromZero)
        };
        line_value[i] = v;
        *rq -= l.quantity;
        *rv -= v;
    }
    for (product_id, warehouse_id, quantity, line) in postings {
        post_valued(
            c,
            &Posting {
                product_id,
                warehouse_id,
                quantity,
                movement_type: "transfer",
                source_type: "stock_transfer",
                source_id: id,
                created_by: actor.user_id,
            },
            None,
            Cost::Total(line_value[line]),
        )
        .await
        .map_err(|e| match e {
            ApiError::Conflict(_) => {
                ApiError::Conflict("not enough stock in the source warehouse".into())
            }
            other => other,
        })?;
    }
    // Reserved stock stays where it is: refuse a transfer that leaves less than is reserved at the source.
    for l in &input.lines {
        crate::reservations::ensure_covered(c, l.product_id, input.from_warehouse_id).await?;
    }
    actor
        .record(
            c,
            "stock_transfer.created",
            "stock_transfer",
            id,
            json!({ "number": number, "lines": input.lines.len() }),
        )
        .await?;
    get(c, id).await
}

pub async fn get(c: &mut PgConnection, id: Uuid) -> Result<Transfer, ApiError> {
    let header: TransferHeader = sqlx::query_as(
        "SELECT t.id, t.number, t.company_id, co.name AS company_name, t.from_warehouse_id, f.code AS from_warehouse_code,
                t.to_warehouse_id, d.code AS to_warehouse_code, t.notes, t.created_by, t.created_at
           FROM stock_transfers t
           JOIN companies co ON co.tenant_id = t.tenant_id AND co.id = t.company_id
           JOIN warehouses f ON f.tenant_id = t.tenant_id AND f.id = t.from_warehouse_id
           JOIN warehouses d ON d.tenant_id = t.tenant_id AND d.id = t.to_warehouse_id
          WHERE t.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or(ApiError::NotFound("stock transfer"))?;
    let lines: Vec<TransferLine> = sqlx::query_as(
        "SELECT l.line_no, l.product_id, p.sku, p.name AS product_name, u.code AS unit_code, l.quantity
           FROM stock_transfer_lines l
           JOIN products p ON p.tenant_id = l.tenant_id AND p.id = l.product_id
           JOIN units_of_measure u ON u.tenant_id = p.tenant_id AND u.id = p.uom_id
          WHERE l.transfer_id = $1 ORDER BY l.line_no",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    Ok(Transfer { header, lines })
}

pub async fn list(c: &mut PgConnection, p: &ListParams) -> Result<TransferPage, ApiError> {
    let limit = p.limit.unwrap_or(25);
    let offset = p.offset.unwrap_or(0);
    if !(1..=200).contains(&limit) || offset < 0 {
        return Err(bad("limit must be 1-200 and offset 0 or more"));
    }
    let pattern = atlas_errors::validate::like_pattern(p.q.as_deref());
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM stock_transfers t WHERE ($1::text IS NULL OR t.number ILIKE $1)",
    )
    .bind(&pattern)
    .fetch_one(&mut *c)
    .await?;
    let items = sqlx::query_as(
        "SELECT t.id, t.number, co.name AS company_name, f.code AS from_warehouse_code, d.code AS to_warehouse_code, t.created_at,
                (SELECT count(*) FROM stock_transfer_lines l WHERE l.transfer_id = t.id) AS line_count
           FROM stock_transfers t
           JOIN companies co ON co.tenant_id = t.tenant_id AND co.id = t.company_id
           JOIN warehouses f ON f.tenant_id = t.tenant_id AND f.id = t.from_warehouse_id
           JOIN warehouses d ON d.tenant_id = t.tenant_id AND d.id = t.to_warehouse_id
          WHERE ($1::text IS NULL OR t.number ILIKE $1)
          ORDER BY t.created_at DESC, t.number DESC LIMIT $2 OFFSET $3",
    )
    .bind(&pattern)
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *c)
    .await?;
    Ok(TransferPage {
        items,
        total,
        limit,
        offset,
    })
}
