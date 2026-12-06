//! Inventory: the stock ledger and its balance projection. `post` is the only way stock changes:
//! it appends an immutable movement and updates the balance in the caller's transaction, so the two
//! can never disagree. Other domains (e.g. goods receipts) call it; nothing edits stock directly.
use atlas_errors::ApiError;
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

/// One change to stock. `quantity` is signed (positive in, negative out) and in the product's unit.
pub struct Posting<'a> {
    pub product_id: Uuid,
    pub warehouse_id: Uuid,
    pub quantity: Decimal,
    /// `receipt`, `reversal` or `adjustment`.
    pub movement_type: &'a str,
    pub source_type: &'a str,
    pub source_id: Uuid,
    pub created_by: Uuid,
}

/// Appends the movement and applies it to the balance. Stock can never go negative: the balance
/// CHECK rejects it and this returns a conflict.
pub async fn post(c: &mut PgConnection, p: &Posting<'_>) -> Result<Uuid, ApiError> {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO stock_movements (tenant_id, company_id, product_id, warehouse_id, quantity, movement_type, source_type, source_id, created_by)
         SELECT w.tenant_id, w.company_id, $1, w.id, $3, $4, $5, $6, $7 FROM warehouses w WHERE w.id = $2
         RETURNING id",
    )
    .bind(p.product_id)
    .bind(p.warehouse_id)
    .bind(p.quantity)
    .bind(p.movement_type)
    .bind(p.source_type)
    .bind(p.source_id)
    .bind(p.created_by)
    .fetch_optional(&mut *c)
    .await?
    .ok_or_else(|| ApiError::Validation("warehouse does not exist".into()))?;
    // Incoming stock may create the balance row. Outgoing stock must find one: an upsert cannot be used,
    // because its proposed (negative) row is checked against `quantity >= 0` before any conflict.
    let balance = if p.quantity.is_sign_negative() {
        sqlx::query(
            "UPDATE stock_balances SET quantity = quantity + $3, updated_at = now()
             WHERE product_id = $1 AND warehouse_id = $2",
        )
        .bind(p.product_id)
        .bind(p.warehouse_id)
        .bind(p.quantity)
        .execute(c)
        .await
        .and_then(|r| {
            if r.rows_affected() == 0 {
                Err(sqlx::Error::RowNotFound)
            } else {
                Ok(())
            }
        })
    } else {
        sqlx::query(
            "INSERT INTO stock_balances (tenant_id, company_id, product_id, warehouse_id, quantity)
             SELECT w.tenant_id, w.company_id, $1, w.id, $3 FROM warehouses w WHERE w.id = $2
             ON CONFLICT (tenant_id, product_id, warehouse_id)
             DO UPDATE SET quantity = stock_balances.quantity + EXCLUDED.quantity, updated_at = now()",
        )
        .bind(p.product_id)
        .bind(p.warehouse_id)
        .bind(p.quantity)
        .execute(c)
        .await
        .map(|_| ())
    };
    match balance {
        Ok(()) => Ok(id),
        // No balance row to take from, or the CHECK refused a negative result.
        Err(sqlx::Error::RowNotFound) => Err(ApiError::Conflict("not enough stock".into())),
        Err(sqlx::Error::Database(e)) if e.code().as_deref() == Some("23514") => {
            Err(ApiError::Conflict("not enough stock".into()))
        }
        Err(e) => Err(e.into()),
    }
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Balance {
    pub company_id: Uuid,
    pub company_name: String,
    pub product_id: Uuid,
    pub sku: String,
    pub product_name: String,
    pub warehouse_id: Uuid,
    pub warehouse_code: String,
    pub unit_code: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub quantity: Decimal,
    pub updated_at: DateTime<Utc>,
}

/// Balances above zero or ever touched, ordered by SKU then warehouse.
pub async fn list_balances(c: &mut PgConnection) -> Result<Vec<Balance>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT b.company_id, co.name AS company_name, b.product_id, p.sku, p.name AS product_name, b.warehouse_id, w.code AS warehouse_code,
                u.code AS unit_code, b.quantity, b.updated_at
         FROM stock_balances b
         JOIN companies co ON co.tenant_id = b.tenant_id AND co.id = b.company_id
         JOIN products p ON p.tenant_id = b.tenant_id AND p.id = b.product_id
         JOIN warehouses w ON w.tenant_id = b.tenant_id AND w.id = b.warehouse_id
         JOIN units_of_measure u ON u.tenant_id = p.tenant_id AND u.id = p.uom_id
         ORDER BY co.name, p.sku, w.code",
    )
    .fetch_all(c)
    .await?)
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Movement {
    pub id: Uuid,
    pub company_id: Uuid,
    pub company_name: String,
    pub product_id: Uuid,
    pub sku: String,
    pub warehouse_id: Uuid,
    pub warehouse_code: String,
    pub unit_code: String,
    /// Signed: positive adds stock, negative removes it.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub quantity: Decimal,
    /// receipt, reversal or adjustment.
    pub movement_type: String,
    /// The document that caused it, e.g. `goods_receipt`.
    pub source_type: String,
    pub source_id: Uuid,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct MovementParams {
    pub product_id: Option<Uuid>,
    pub warehouse_id: Option<Uuid>,
    /// 1-200, default 25.
    pub limit: Option<i64>,
    /// Default 0.
    pub offset: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MovementPage {
    pub items: Vec<Movement>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

/// Stock history, newest first.
pub async fn list_movements(
    c: &mut PgConnection,
    p: &MovementParams,
) -> Result<MovementPage, ApiError> {
    let limit = p.limit.unwrap_or(25);
    let offset = p.offset.unwrap_or(0);
    if !(1..=200).contains(&limit) || offset < 0 {
        return Err(ApiError::Validation(
            "limit must be 1-200 and offset 0 or more".into(),
        ));
    }
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM stock_movements m
         WHERE ($1::uuid IS NULL OR m.product_id = $1) AND ($2::uuid IS NULL OR m.warehouse_id = $2)",
    )
    .bind(p.product_id)
    .bind(p.warehouse_id)
    .fetch_one(&mut *c)
    .await?;
    let items = sqlx::query_as(
        "SELECT m.id, m.company_id, co.name AS company_name, m.product_id, p.sku, m.warehouse_id, w.code AS warehouse_code, u.code AS unit_code,
                m.quantity, m.movement_type, m.source_type, m.source_id, m.created_at
         FROM stock_movements m
         JOIN companies co ON co.tenant_id = m.tenant_id AND co.id = m.company_id
         JOIN products p ON p.tenant_id = m.tenant_id AND p.id = m.product_id
         JOIN warehouses w ON w.tenant_id = m.tenant_id AND w.id = m.warehouse_id
         JOIN units_of_measure u ON u.tenant_id = p.tenant_id AND u.id = p.uom_id
         WHERE ($1::uuid IS NULL OR m.product_id = $1) AND ($2::uuid IS NULL OR m.warehouse_id = $2)
         ORDER BY m.created_at DESC, m.id DESC LIMIT $3 OFFSET $4",
    )
    .bind(p.product_id)
    .bind(p.warehouse_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(c)
    .await?;
    Ok(MovementPage {
        items,
        total,
        limit,
        offset,
    })
}
