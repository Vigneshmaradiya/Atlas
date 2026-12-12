//! Read-only stock reports (ADR 0028): the ledger for one product with a running balance, and a per-warehouse overview.
//! Nothing here writes; both read the append-only ledger and the balance projection.
use atlas_errors::ApiError;
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct LedgerRow {
    pub id: Uuid,
    pub warehouse_id: Uuid,
    pub warehouse_code: String,
    pub unit_code: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub quantity: Decimal,
    pub movement_type: String,
    pub source_type: String,
    pub source_id: Uuid,
    /// Stock after this movement, counted from the first movement ever (of the chosen warehouse, or all warehouses).
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub balance: Decimal,
    pub created_at: DateTime<Utc>,
}

/// `product_id` is required: a running balance only means something for one product.
#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct LedgerParams {
    pub product_id: Uuid,
    pub warehouse_id: Option<Uuid>,
    /// First day to include (UTC), `YYYY-MM-DD`.
    pub from: Option<NaiveDate>,
    /// Last day to include (UTC), `YYYY-MM-DD`.
    pub to: Option<NaiveDate>,
    /// receipt, reversal, adjustment, transfer or issue.
    pub movement_type: Option<String>,
    /// 1-200, default 25.
    pub limit: Option<i64>,
    /// Default 0.
    pub offset: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LedgerPage {
    /// Oldest first.
    pub items: Vec<LedgerRow>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
    /// Stock just before `from` (0 when there is no `from`).
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub opening_balance: Decimal,
}

pub async fn ledger(c: &mut PgConnection, p: &LedgerParams) -> Result<LedgerPage, ApiError> {
    let limit = p.limit.unwrap_or(25);
    let offset = p.offset.unwrap_or(0);
    if !(1..=200).contains(&limit) || offset < 0 {
        return Err(ApiError::Validation(
            "limit must be 1-200 and offset 0 or more".into(),
        ));
    }
    if matches!((p.from, p.to), (Some(f), Some(t)) if f > t) {
        return Err(ApiError::Validation("from must not be after to".into()));
    }
    // The running balance is windowed over the whole history first; the date and type filters apply after,
    // so a filtered view still shows true balances. Both fragments are constants, no request text.
    const BASE: &str = "WITH l AS (
            SELECT m.id, m.warehouse_id, m.quantity, m.movement_type, m.source_type, m.source_id, m.created_at,
                   sum(m.quantity) OVER (ORDER BY m.created_at, m.id) AS balance
            FROM stock_movements m
            WHERE m.product_id = $1 AND ($2::uuid IS NULL OR m.warehouse_id = $2))";
    const FILTER: &str = "WHERE ($3::date IS NULL OR l.created_at >= $3::date)
              AND ($4::date IS NULL OR l.created_at < ($4::date + 1))
              AND ($5::text IS NULL OR l.movement_type = $5)";
    // The count needs no running balance, so it skips the window over the whole history (ADR 0054: 25,000 rows for a hot product).
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM stock_movements l
         WHERE l.product_id = $1 AND ($2::uuid IS NULL OR l.warehouse_id = $2)
           AND ($3::date IS NULL OR l.created_at >= $3::date)
           AND ($4::date IS NULL OR l.created_at < ($4::date + 1))
           AND ($5::text IS NULL OR l.movement_type = $5)",
    )
    .bind(p.product_id)
    .bind(p.warehouse_id)
    .bind(p.from)
    .bind(p.to)
    .bind(&p.movement_type)
    .fetch_one(&mut *c)
    .await?;
    let opening_balance: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(sum(m.quantity), 0) FROM stock_movements m
         WHERE m.product_id = $1 AND ($2::uuid IS NULL OR m.warehouse_id = $2)
           AND $3::date IS NOT NULL AND m.created_at < $3::date",
    )
    .bind(p.product_id)
    .bind(p.warehouse_id)
    .bind(p.from)
    .fetch_one(&mut *c)
    .await?;
    let items = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{BASE} SELECT l.id, l.warehouse_id, w.code AS warehouse_code, u.code AS unit_code, l.quantity, l.movement_type,
                l.source_type, l.source_id, l.balance, l.created_at
         FROM l
         JOIN warehouses w ON w.id = l.warehouse_id
         JOIN products p ON p.id = $1
         JOIN units_of_measure u ON u.tenant_id = p.tenant_id AND u.id = p.uom_id
         {FILTER} ORDER BY l.created_at, l.id LIMIT $6 OFFSET $7"
    )))
    .bind(p.product_id)
    .bind(p.warehouse_id)
    .bind(p.from)
    .bind(p.to)
    .bind(&p.movement_type)
    .bind(limit)
    .bind(offset)
    .fetch_all(c)
    .await?;
    Ok(LedgerPage {
        items,
        total,
        limit,
        offset,
        opening_balance,
    })
}

/// One warehouse. Quantities add up across products, so with mixed units they are counts of units, not weights.
#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct WarehouseOverview {
    pub warehouse_id: Uuid,
    pub warehouse_code: String,
    pub warehouse_name: String,
    pub company_name: String,
    /// Products with stock above zero here.
    pub products: i64,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub on_hand: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub reserved: Decimal,
    /// `on_hand - reserved`; negative is possible after a count.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub available: Decimal,
    /// Active products at or below their reorder level here.
    pub below_reorder: i64,
}

pub async fn overview(c: &mut PgConnection) -> Result<Vec<WarehouseOverview>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT w.id AS warehouse_id, w.code AS warehouse_code, w.name AS warehouse_name, co.name AS company_name,
                (SELECT count(*) FROM stock_balances b WHERE b.warehouse_id = w.id AND b.quantity > 0) AS products,
                s.on_hand, s.reserved, s.on_hand - s.reserved AS available,
                (SELECT count(*) FROM reorder_levels l
                   JOIN products p ON p.tenant_id = l.tenant_id AND p.id = l.product_id
                   LEFT JOIN stock_balances b ON b.tenant_id = l.tenant_id AND b.warehouse_id = l.warehouse_id AND b.product_id = l.product_id
                  WHERE l.warehouse_id = w.id AND p.active AND coalesce(b.quantity, 0) <= l.level) AS below_reorder
         FROM warehouses w
         JOIN companies co ON co.tenant_id = w.tenant_id AND co.id = w.company_id
         CROSS JOIN LATERAL (SELECT
              COALESCE((SELECT sum(b.quantity) FROM stock_balances b WHERE b.warehouse_id = w.id), 0) AS on_hand,
              COALESCE((SELECT sum(r.quantity) FROM stock_reservations r WHERE r.warehouse_id = w.id AND r.status = 'active'), 0) AS reserved) s
         WHERE w.active
         ORDER BY co.name, w.code",
    )
    .fetch_all(c)
    .await?)
}
