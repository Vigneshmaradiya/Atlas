//! Deliveries (goods issue) against a confirmed sales order. Each posts negative `issue` movements through
//! `atlas_inventory::post` in the same transaction and refuses stock reserved for someone else. A delivery is
//! never edited; a mistake is undone by a reversal, which posts positive `reversal` movements.
use crate::{bad, orders, ListParams, MAX_LINES};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_inventory::reservations::{self, ReservationInput};
use atlas_inventory::{post, post_valued, Cost, Posting};
use chrono::{DateTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Deserialize, ToSchema)]
pub struct DeliveryLineInput {
    pub sales_order_line_id: Uuid,
    /// Greater than 0, at most 4 decimal places, no more than is left to deliver. A string.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "2")]
    pub quantity: Decimal,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DeliveryInput {
    /// The day the goods left (ADR 0038). Default: today. Not in the future and not before the order date (422); the stock
    /// movements and the journal entry are dated that day, so its fiscal period must be open (409).
    #[serde(default)]
    pub delivered_on: Option<chrono::NaiveDate>,
    pub notes: Option<String>,
    pub lines: Vec<DeliveryLineInput>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DeliveryReverseInput {
    /// 1-500 characters.
    pub reason: String,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct DeliveryHeader {
    pub id: Uuid,
    pub number: String,
    pub company_id: Uuid,
    pub sales_order_id: Uuid,
    pub order_number: String,
    pub customer_name: String,
    pub warehouse_id: Uuid,
    pub warehouse_code: String,
    pub notes: Option<String>,
    pub delivered_by: Uuid,
    pub delivered_at: DateTime<Utc>,
    /// Set once the delivery has been reversed.
    pub reversal_reason: Option<String>,
    pub reversed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct DeliveryLine {
    pub sales_order_line_id: Uuid,
    pub product_id: Uuid,
    pub sku: String,
    pub product_name: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub quantity: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SalesDelivery {
    #[serde(flatten)]
    pub header: DeliveryHeader,
    pub lines: Vec<DeliveryLine>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DeliveryPage {
    pub items: Vec<DeliveryHeader>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

macro_rules! select {
    () => {
        "SELECT d.id, d.number, d.company_id, d.sales_order_id, o.number AS order_number, cu.name AS customer_name,
                d.warehouse_id, w.code AS warehouse_code, d.notes, d.delivered_by, d.delivered_at,
                r.reason AS reversal_reason, r.reversed_at
           FROM deliveries d
           JOIN sales_orders o ON o.tenant_id = d.tenant_id AND o.id = d.sales_order_id
           JOIN customers cu ON cu.tenant_id = o.tenant_id AND cu.id = o.customer_id
           JOIN warehouses w ON w.tenant_id = d.tenant_id AND w.id = d.warehouse_id
           LEFT JOIN delivery_reversals r ON r.tenant_id = d.tenant_id AND r.delivery_id = d.id"
    };
}

pub async fn get(c: &mut PgConnection, id: Uuid) -> Result<SalesDelivery, ApiError> {
    let header: DeliveryHeader = sqlx::query_as(concat!(select!(), " WHERE d.id = $1"))
        .bind(id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(ApiError::NotFound("delivery"))?;
    let lines = sqlx::query_as(
        "SELECT l.sales_order_line_id, l.product_id, p.sku, p.name AS product_name, l.quantity
           FROM delivery_lines l JOIN products p ON p.tenant_id = l.tenant_id AND p.id = l.product_id
          WHERE l.delivery_id = $1 ORDER BY l.sales_order_line_id",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    Ok(SalesDelivery { header, lines })
}

/// Deliveries newest first, optionally for one order. `q` matches the delivery or order number or the customer name.
pub async fn list(
    c: &mut PgConnection,
    p: &ListParams,
    order_id: Option<Uuid>,
) -> Result<DeliveryPage, ApiError> {
    let (pattern, limit, offset) = p.args(&[])?;
    let filter = "($1::text IS NULL OR d.number ILIKE $1 OR o.number ILIKE $1 OR cu.name ILIKE $1) AND ($2::uuid IS NULL OR d.sales_order_id = $2)";
    let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM deliveries d JOIN sales_orders o ON o.tenant_id = d.tenant_id AND o.id = d.sales_order_id
           JOIN customers cu ON cu.tenant_id = o.tenant_id AND cu.id = o.customer_id WHERE {filter}"
    )))
    .bind(&pattern)
    .bind(order_id)
    .fetch_one(&mut *c)
    .await?;
    let items = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{} WHERE {filter} ORDER BY d.delivered_at DESC, d.number DESC LIMIT $3 OFFSET $4",
        select!()
    )))
    .bind(&pattern)
    .bind(order_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *c)
    .await?;
    Ok(DeliveryPage {
        items,
        total,
        limit,
        offset,
    })
}

/// Order status from what is delivered: nothing -> confirmed, everything -> delivered, otherwise partially_delivered.
async fn refresh_status(c: &mut PgConnection, order_id: Uuid) -> Result<String, ApiError> {
    let (delivered, open): (Decimal, i64) = sqlx::query_as(
        "SELECT COALESCE(sum(delivered_quantity), 0), count(*) FILTER (WHERE delivered_quantity < quantity)
           FROM sales_order_lines WHERE sales_order_id = $1",
    )
    .bind(order_id)
    .fetch_one(&mut *c)
    .await?;
    let status = if delivered.is_zero() {
        "confirmed"
    } else if open == 0 {
        "delivered"
    } else {
        "partially_delivered"
    };
    sqlx::query("UPDATE sales_orders SET status = $2, updated_at = now() WHERE id = $1")
        .bind(order_id)
        .bind(status)
        .execute(&mut *c)
        .await?;
    Ok(status.to_owned())
}

/// Delivers part or all of a confirmed order. A line's own reservation is released first (its stock is the stock being
/// delivered); after the issue, the warehouse must still cover everyone else's reservations (409 otherwise). When the
/// order reserves stock, what is left undelivered is reserved again.
pub async fn create(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    order_id: Uuid,
    input: DeliveryInput,
) -> Result<SalesDelivery, ApiError> {
    if input.lines.is_empty() || input.lines.len() > MAX_LINES {
        return Err(bad(format!("a delivery needs 1-{MAX_LINES} lines")));
    }
    let notes = input
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned);
    if notes.as_ref().is_some_and(|n| n.chars().count() > 1000) {
        return Err(bad("notes must be at most 1000 characters"));
    }
    let mut seen = std::collections::HashSet::new();
    for (i, l) in input.lines.iter().enumerate() {
        if l.quantity <= Decimal::ZERO || l.quantity >= Decimal::from(1_000_000_000_000_i64) {
            return Err(bad(format!(
                "line {}: quantity must be greater than 0",
                i + 1
            )));
        }
        if l.quantity.normalize().scale() > 4 {
            return Err(bad(format!("line {}: at most 4 decimal places", i + 1)));
        }
        if !seen.insert(l.sales_order_line_id) {
            return Err(bad(format!("line {}: order line appears twice", i + 1)));
        }
    }
    let status = orders::lock(c, order_id).await?;
    if status != "confirmed" && status != "partially_delivered" {
        return Err(ApiError::Conflict(format!(
            "an order in status {status} cannot be delivered"
        )));
    }
    let (company_id, warehouse_id, number, reserve, needed_by, order_date): (Uuid, Uuid, String, bool, Option<chrono::NaiveDate>, chrono::NaiveDate) =
        sqlx::query_as("SELECT company_id, warehouse_id, number, reserve_stock, delivery_date, order_date FROM sales_orders WHERE id = $1")
            .bind(order_id)
            .fetch_one(&mut *c)
            .await?;
    let at = atlas_inventory::document_time(input.delivered_on, "the delivery date")?;
    if input.delivered_on.is_some_and(|d| d < order_date) {
        return Err(bad(format!(
            "the delivery date cannot be before the order date ({order_date})"
        )));
    }
    let ids: Vec<Uuid> = input.lines.iter().map(|l| l.sales_order_line_id).collect();
    let rows: Vec<(Uuid, Uuid, i32, Decimal, Decimal, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, product_id, line_no, quantity, delivered_quantity, reservation_id
           FROM sales_order_lines WHERE sales_order_id = $1 AND id = ANY($2) ORDER BY line_no FOR UPDATE",
    )
    .bind(order_id)
    .bind(&ids)
    .fetch_all(&mut *c)
    .await?;
    if rows.len() != ids.len() {
        return Err(bad("a line does not belong to this sales order"));
    }
    let qty_of = |id: Uuid| {
        input
            .lines
            .iter()
            .find(|l| l.sales_order_line_id == id)
            .map(|l| l.quantity)
            .unwrap_or_default()
    };
    for (id, _, line_no, quantity, delivered, _) in &rows {
        if qty_of(*id) > quantity - delivered {
            return Err(ApiError::Conflict(format!(
                "line {line_no}: only {} left to deliver",
                (quantity - delivered).normalize()
            )));
        }
    }

    let doc_number = atlas_inventory::next_number(c, company_id, "delivery", "DL").await?;
    let delivery_id: Uuid = sqlx::query_scalar(
        "INSERT INTO deliveries (tenant_id, number, company_id, sales_order_id, warehouse_id, notes, delivered_by, delivered_at)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, COALESCE($7, now())) RETURNING id",
    )
    .bind(&doc_number)
    .bind(company_id)
    .bind(order_id)
    .bind(warehouse_id)
    .bind(&notes)
    .bind(actor.user_id)
    .bind(at)
    .fetch_one(&mut *c)
    .await?;
    for (line_id, product_id, _, _, _, reservation) in &rows {
        let qty = qty_of(*line_id);
        orders::release_line(c, actor, *line_id, *reservation).await?;
        sqlx::query("UPDATE sales_order_lines SET delivered_quantity = delivered_quantity + $2 WHERE id = $1")
            .bind(line_id)
            .bind(qty)
            .execute(&mut *c)
            .await?;
        sqlx::query(
            "INSERT INTO delivery_lines (tenant_id, delivery_id, sales_order_line_id, product_id, quantity)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4)",
        )
        .bind(delivery_id)
        .bind(line_id)
        .bind(product_id)
        .bind(qty)
        .execute(&mut *c)
        .await?;
        post_valued(
            c,
            &Posting {
                product_id: *product_id,
                warehouse_id,
                quantity: -qty,
                movement_type: "issue",
                source_type: "delivery",
                source_id: delivery_id,
                created_by: actor.user_id,
            },
            at,
            Cost::Auto,
        )
        .await
        .map_err(|e| match e {
            ApiError::Conflict(_) => ApiError::Conflict(format!(
                "not enough stock on hand to deliver line of product {product_id}"
            )),
            other => other,
        })?;
        // What is left in the warehouse must still cover everyone else's reservations.
        reservations::ensure_covered(c, *product_id, warehouse_id).await?;
    }
    let new_status = refresh_status(c, order_id).await?;
    if reserve {
        // Re-reserve what is still to be delivered on the lines touched here.
        for (line_id, product_id, line_no, quantity, delivered, _) in &rows {
            let left = quantity - delivered - qty_of(*line_id);
            if left > Decimal::ZERO {
                let r = reservations::create(
                    c,
                    actor,
                    ReservationInput {
                        warehouse_id,
                        product_id: *product_id,
                        quantity: left,
                        reference: format!("{number} line {line_no}"),
                        needed_by,
                    },
                )
                .await?;
                sqlx::query("UPDATE sales_order_lines SET reservation_id = $2 WHERE id = $1")
                    .bind(line_id)
                    .bind(r.id)
                    .execute(&mut *c)
                    .await?;
            }
        }
    }
    actor
        .record(
            c,
            "delivery.created",
            "delivery",
            delivery_id,
            json!({ "number": doc_number, "sales_order": number, "order_status": new_status }),
        )
        .await?;
    get(c, delivery_id).await
}

/// Undoes a delivery: puts the stock back with `reversal` movements and re-opens the quantities on the order. Once only.
/// Reservations released by the delivery are not restored.
pub async fn reverse(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    delivery_id: Uuid,
    reason: &str,
) -> Result<SalesDelivery, ApiError> {
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 500 {
        return Err(bad("a reason of 1-500 characters is required"));
    }
    let (order_id, warehouse_id): (Uuid, Uuid) =
        sqlx::query_as("SELECT sales_order_id, warehouse_id FROM deliveries WHERE id = $1")
            .bind(delivery_id)
            .fetch_optional(&mut *c)
            .await?
            .ok_or(ApiError::NotFound("delivery"))?;
    // Same lock order as `create` (order row first).
    orders::lock(c, order_id).await?;
    let already: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM delivery_reversals WHERE delivery_id = $1)",
    )
    .bind(delivery_id)
    .fetch_one(&mut *c)
    .await?;
    if already {
        return Err(ApiError::Conflict(
            "this delivery was already reversed".into(),
        ));
    }
    let lines: Vec<(Uuid, Uuid, Decimal)> = sqlx::query_as(
        "SELECT sales_order_line_id, product_id, quantity FROM delivery_lines WHERE delivery_id = $1 ORDER BY sales_order_line_id",
    )
    .bind(delivery_id)
    .fetch_all(&mut *c)
    .await?;
    for (line_id, product_id, qty) in &lines {
        sqlx::query("UPDATE sales_order_lines SET delivered_quantity = delivered_quantity - $2 WHERE id = $1")
            .bind(line_id)
            .bind(qty)
            .execute(&mut *c)
            .await?;
        post(
            c,
            &Posting {
                product_id: *product_id,
                warehouse_id,
                quantity: *qty,
                movement_type: "reversal",
                source_type: "delivery",
                source_id: delivery_id,
                created_by: actor.user_id,
            },
        )
        .await?;
    }
    sqlx::query(
        "INSERT INTO delivery_reversals (tenant_id, delivery_id, reason, reversed_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3)",
    )
    .bind(delivery_id)
    .bind(reason)
    .bind(actor.user_id)
    .execute(&mut *c)
    .await?;
    let new_status = refresh_status(c, order_id).await?;
    actor
        .record(
            c,
            "delivery.reversed",
            "delivery",
            delivery_id,
            json!({ "reason": reason, "order_status": new_status }),
        )
        .await?;
    get(c, delivery_id).await
}
