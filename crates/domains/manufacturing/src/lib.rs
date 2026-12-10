//! Manufacturing foundation (ADR 0036): versioned bills of materials, production orders that reserve components on
//! release, partial completions that consume components and receive the finished product in one transaction, and
//! reversal by opposite movements. Accepted without a production review and with no compliance claim.
//! Stock only ever changes through `atlas_inventory::post`.
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_inventory::reservations::{self, ReservationInput};
use atlas_inventory::{next_number, original_value, post, post_valued, Cost, Posting};
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

fn bad(m: impl Into<String>) -> ApiError {
    ApiError::Validation(m.into())
}

fn check_qty(q: Decimal, what: &str) -> Result<(), ApiError> {
    if q <= Decimal::ZERO || q >= Decimal::from(1_000_000_000_000_i64) || q.normalize().scale() > 4
    {
        return Err(bad(format!(
            "{what} must be greater than 0 with at most 4 decimal places"
        )));
    }
    Ok(())
}

/// Component quantity for `qty` finished units: qty x per x (1 + scrap/100), 4 places, half away from zero.
pub fn required(qty: Decimal, per: Decimal, scrap: Decimal) -> Decimal {
    (qty * per * (Decimal::ONE + scrap / Decimal::from(100)))
        .round_dp_with_strategy(4, RoundingStrategy::MidpointAwayFromZero)
}

// ---- Bills of materials ----

#[derive(Debug, Deserialize, ToSchema)]
pub struct BomLineInput {
    pub component_product_id: Uuid,
    /// Per ONE finished unit, in the component's own unit. Greater than 0, at most 4 decimal places.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "2")]
    pub quantity_per: Decimal,
    /// 0 up to (not including) 100, at most 4 decimal places. Default 0.
    #[serde(default, with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>, example = "5")]
    pub scrap_percent: Option<Decimal>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct BomInput {
    pub product_id: Uuid,
    /// Up to 200 characters.
    pub note: Option<String>,
    /// 1-200 lines, one per component.
    pub lines: Vec<BomLineInput>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct BomHeader {
    pub id: Uuid,
    pub product_id: Uuid,
    pub sku: String,
    pub product_name: String,
    /// 1 for the first BOM of the product; every change adds the next number. The highest is current.
    pub version: i32,
    pub current: bool,
    pub note: Option<String>,
    pub line_count: i64,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct BomLine {
    pub component_product_id: Uuid,
    pub sku: String,
    pub product_name: String,
    pub unit_code: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub quantity_per: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub scrap_percent: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Bom {
    pub header: BomHeader,
    pub lines: Vec<BomLine>,
}

#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct BomFilter {
    pub product_id: Option<Uuid>,
}

macro_rules! bom_select {
    () => {
        "SELECT b.id, b.product_id, p.sku, p.name AS product_name, b.version,
                b.version = (SELECT max(x.version) FROM boms x WHERE x.tenant_id = b.tenant_id AND x.product_id = b.product_id) AS current,
                b.note, (SELECT count(*) FROM bom_lines l WHERE l.tenant_id = b.tenant_id AND l.bom_id = b.id) AS line_count,
                b.created_by, b.created_at
           FROM boms b JOIN products p ON p.tenant_id = b.tenant_id AND p.id = b.product_id"
    };
}

pub async fn list_boms(c: &mut PgConnection, f: &BomFilter) -> Result<Vec<BomHeader>, ApiError> {
    Ok(sqlx::query_as(concat!(
        bom_select!(),
        " WHERE ($1::uuid IS NULL OR b.product_id = $1) ORDER BY p.sku, b.version DESC"
    ))
    .bind(f.product_id)
    .fetch_all(c)
    .await?)
}

pub async fn get_bom(c: &mut PgConnection, id: Uuid) -> Result<Bom, ApiError> {
    let header: BomHeader = sqlx::query_as(concat!(bom_select!(), " WHERE b.id = $1"))
        .bind(id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(ApiError::NotFound("bill of materials"))?;
    let lines = sqlx::query_as(
        "SELECT l.component_product_id, p.sku, p.name AS product_name, u.code AS unit_code, l.quantity_per, l.scrap_percent
           FROM bom_lines l
           JOIN products p ON p.tenant_id = l.tenant_id AND p.id = l.component_product_id
           JOIN units_of_measure u ON u.tenant_id = p.tenant_id AND u.id = p.uom_id
          WHERE l.bom_id = $1 ORDER BY p.sku",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    Ok(Bom { header, lines })
}

async fn active_product(c: &mut PgConnection, id: Uuid, what: &str) -> Result<(), ApiError> {
    let a: Option<bool> = sqlx::query_scalar("SELECT active FROM products WHERE id = $1")
        .bind(id)
        .fetch_optional(c)
        .await?;
    if a != Some(true) {
        return Err(bad(format!("{what} does not exist or is inactive")));
    }
    Ok(())
}

/// Writes the next version for the product. Earlier versions stay as they were.
pub async fn create_bom(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: BomInput,
) -> Result<Bom, ApiError> {
    if input.lines.is_empty() || input.lines.len() > 200 {
        return Err(bad("a BOM needs 1-200 lines"));
    }
    let note = input
        .note
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty());
    if note.is_some_and(|n| n.chars().count() > 200) {
        return Err(bad("note is at most 200 characters"));
    }
    active_product(c, input.product_id, "finished product").await?;
    let mut seen = std::collections::HashSet::new();
    for l in &input.lines {
        check_qty(l.quantity_per, "quantity per")?;
        let s = l.scrap_percent.unwrap_or_default();
        if s.is_sign_negative() || s >= Decimal::from(100) || s.normalize().scale() > 4 {
            return Err(bad(
                "scrap percent must be 0 or more and under 100, with at most 4 decimal places",
            ));
        }
        if l.component_product_id == input.product_id {
            return Err(bad("a product cannot be its own component"));
        }
        if !seen.insert(l.component_product_id) {
            return Err(bad("a component appears once per BOM"));
        }
        active_product(c, l.component_product_id, "component").await?;
    }
    let version: i32 =
        sqlx::query_scalar("SELECT COALESCE(max(version), 0) + 1 FROM boms WHERE product_id = $1")
            .bind(input.product_id)
            .fetch_one(&mut *c)
            .await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO boms (tenant_id, product_id, version, note, created_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4) RETURNING id",
    )
    .bind(input.product_id)
    .bind(version)
    .bind(note)
    .bind(actor.user_id)
    .fetch_one(&mut *c)
    .await
    .map_err(|e| match e {
        sqlx::Error::Database(d) if d.code().as_deref() == Some("23505") => {
            ApiError::Conflict("another version was just created; try again".into())
        }
        e => e.into(),
    })?;
    for l in &input.lines {
        sqlx::query(
            "INSERT INTO bom_lines (tenant_id, bom_id, component_product_id, quantity_per, scrap_percent)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4)",
        )
        .bind(id)
        .bind(l.component_product_id)
        .bind(l.quantity_per)
        .bind(l.scrap_percent.unwrap_or_default())
        .execute(&mut *c)
        .await?;
    }
    actor
        .record(
            c,
            "bom.created",
            "bom",
            id,
            json!({ "product_id": input.product_id, "version": version }),
        )
        .await?;
    get_bom(c, id).await
}

// ---- Production orders ----

#[derive(Debug, Deserialize, ToSchema)]
pub struct ProductionOrderInput {
    pub product_id: Uuid,
    /// A BOM of that product. Default: its current (highest) version.
    pub bom_id: Option<Uuid>,
    /// The warehouse the components are taken from and reserved in. Decides the company.
    pub warehouse_id: Uuid,
    /// Greater than 0, at most 4 decimal places, in the finished product's unit.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "10")]
    pub quantity: Decimal,
    pub due_date: Option<NaiveDate>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ProductionOrder {
    pub id: Uuid,
    pub number: String,
    /// draft, released, in_progress, completed or cancelled.
    pub status: String,
    pub company_id: Uuid,
    pub warehouse_id: Uuid,
    pub warehouse_code: String,
    pub product_id: Uuid,
    pub sku: String,
    pub product_name: String,
    pub unit_code: String,
    pub bom_id: Uuid,
    pub bom_version: i32,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub quantity_planned: Decimal,
    /// Completed and not reversed.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub quantity_produced: Decimal,
    pub due_date: Option<NaiveDate>,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub released_at: Option<DateTime<Utc>>,
    pub closed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Completion {
    pub id: Uuid,
    pub seq: i32,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub quantity: Decimal,
    pub receipt_warehouse_id: Uuid,
    pub receipt_warehouse_code: String,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    /// Set when the completion was reversed.
    pub reversed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, sqlx::FromRow)]
struct CompRow {
    product_id: Uuid,
    sku: String,
    product_name: String,
    unit_code: String,
    quantity_per: Decimal,
    scrap_percent: Decimal,
    consumed: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ProductionOrderComponent {
    pub product_id: Uuid,
    pub sku: String,
    pub product_name: String,
    pub unit_code: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub quantity_per: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub scrap_percent: Decimal,
    /// For the whole planned quantity.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub required: Decimal,
    /// Taken out so far by completions that were not reversed.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub consumed: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ProductionOrderDetail {
    pub order: ProductionOrder,
    pub components: Vec<ProductionOrderComponent>,
    pub completions: Vec<Completion>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ProductionOrderPage {
    pub items: Vec<ProductionOrder>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ProductionOrderListParams {
    /// Matches the number or the finished product's SKU.
    pub q: Option<String>,
    pub status: Option<String>,
    /// 1-200, default 25.
    pub limit: Option<i64>,
    /// Default 0.
    pub offset: Option<i64>,
}

const STATUSES: [&str; 5] = ["draft", "released", "in_progress", "completed", "cancelled"];

macro_rules! order_select {
    () => {
        "SELECT o.id, o.number, o.status, o.company_id, o.warehouse_id, w.code AS warehouse_code, o.product_id, p.sku,
                p.name AS product_name, u.code AS unit_code, o.bom_id, b.version AS bom_version, o.quantity_planned,
                COALESCE((SELECT sum(pc.quantity) FROM production_completions pc WHERE pc.tenant_id = o.tenant_id AND pc.order_id = o.id
                   AND NOT EXISTS (SELECT 1 FROM production_completion_reversals r WHERE r.tenant_id = pc.tenant_id AND r.completion_id = pc.id)), 0) AS quantity_produced,
                o.due_date, o.created_by, o.created_at, o.released_at, o.closed_at
           FROM production_orders o
           JOIN warehouses w ON w.tenant_id = o.tenant_id AND w.id = o.warehouse_id
           JOIN products p ON p.tenant_id = o.tenant_id AND p.id = o.product_id
           JOIN units_of_measure u ON u.tenant_id = p.tenant_id AND u.id = p.uom_id
           JOIN boms b ON b.tenant_id = o.tenant_id AND b.id = o.bom_id"
    };
}

/// Consumed = completion lines of completions that were not reversed.
macro_rules! comp_select {
    () => {
        "SELECT c.product_id, p.sku, p.name AS product_name, u.code AS unit_code, c.quantity_per, c.scrap_percent,
                COALESCE((SELECT sum(l.quantity) FROM production_completion_lines l
                   JOIN production_completions pc ON pc.tenant_id = l.tenant_id AND pc.id = l.completion_id
                  WHERE pc.order_id = c.order_id AND l.product_id = c.product_id
                    AND NOT EXISTS (SELECT 1 FROM production_completion_reversals r WHERE r.tenant_id = pc.tenant_id AND r.completion_id = pc.id)), 0) AS consumed
           FROM production_order_components c
           JOIN products p ON p.tenant_id = c.tenant_id AND p.id = c.product_id
           JOIN units_of_measure u ON u.tenant_id = p.tenant_id AND u.id = p.uom_id
          WHERE c.order_id = $1 ORDER BY p.sku"
    };
}

pub async fn get_order(c: &mut PgConnection, id: Uuid) -> Result<ProductionOrder, ApiError> {
    sqlx::query_as(concat!(order_select!(), " WHERE o.id = $1"))
        .bind(id)
        .fetch_optional(c)
        .await?
        .ok_or(ApiError::NotFound("production order"))
}

pub async fn order_detail(
    c: &mut PgConnection,
    id: Uuid,
) -> Result<ProductionOrderDetail, ApiError> {
    let order = get_order(c, id).await?;
    let rows: Vec<CompRow> = sqlx::query_as(comp_select!())
        .bind(id)
        .fetch_all(&mut *c)
        .await?;
    let components = rows
        .into_iter()
        .map(|r| ProductionOrderComponent {
            required: required(order.quantity_planned, r.quantity_per, r.scrap_percent),
            product_id: r.product_id,
            sku: r.sku,
            product_name: r.product_name,
            unit_code: r.unit_code,
            quantity_per: r.quantity_per,
            scrap_percent: r.scrap_percent,
            consumed: r.consumed,
        })
        .collect();
    let completions = sqlx::query_as(
        "SELECT pc.id, pc.seq, pc.quantity, pc.receipt_warehouse_id, w.code AS receipt_warehouse_code, pc.created_by, pc.created_at,
                (SELECT r.created_at FROM production_completion_reversals r WHERE r.tenant_id = pc.tenant_id AND r.completion_id = pc.id) AS reversed_at
           FROM production_completions pc JOIN warehouses w ON w.tenant_id = pc.tenant_id AND w.id = pc.receipt_warehouse_id
          WHERE pc.order_id = $1 ORDER BY pc.seq",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    Ok(ProductionOrderDetail {
        order,
        components,
        completions,
    })
}

pub async fn list_orders(
    c: &mut PgConnection,
    p: &ProductionOrderListParams,
) -> Result<ProductionOrderPage, ApiError> {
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
        "SELECT count(*) FROM production_orders o JOIN products p ON p.tenant_id = o.tenant_id AND p.id = o.product_id
          WHERE ($1::text IS NULL OR o.number ILIKE $1 OR p.sku ILIKE $1) AND ($2::text IS NULL OR o.status = $2)",
    )
    .bind(&pattern)
    .bind(&p.status)
    .fetch_one(&mut *c)
    .await?;
    let items = sqlx::query_as(concat!(
        order_select!(),
        " WHERE ($1::text IS NULL OR o.number ILIKE $1 OR p.sku ILIKE $1) AND ($2::text IS NULL OR o.status = $2)
          ORDER BY o.created_at DESC, o.number DESC LIMIT $3 OFFSET $4"
    ))
    .bind(&pattern)
    .bind(&p.status)
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *c)
    .await?;
    Ok(ProductionOrderPage {
        items,
        total,
        limit,
        offset,
    })
}

/// The warehouse's company, refusing a missing or inactive warehouse.
async fn warehouse_company(c: &mut PgConnection, id: Uuid) -> Result<Uuid, ApiError> {
    let w: Option<(Uuid, bool)> =
        sqlx::query_as("SELECT company_id, active FROM warehouses WHERE id = $1")
            .bind(id)
            .fetch_optional(c)
            .await?;
    match w {
        None => Err(bad("warehouse does not exist")),
        Some((_, false)) => Err(bad("warehouse is inactive")),
        Some((co, true)) => Ok(co),
    }
}

pub async fn create_order(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: ProductionOrderInput,
) -> Result<ProductionOrderDetail, ApiError> {
    check_qty(input.quantity, "quantity")?;
    active_product(c, input.product_id, "product").await?;
    let company = warehouse_company(c, input.warehouse_id).await?;
    let bom: Option<Uuid> = match input.bom_id {
        Some(b) => {
            sqlx::query_scalar("SELECT id FROM boms WHERE id = $1 AND product_id = $2")
                .bind(b)
                .bind(input.product_id)
                .fetch_optional(&mut *c)
                .await?
        }
        None => {
            sqlx::query_scalar(
                "SELECT id FROM boms WHERE product_id = $1 ORDER BY version DESC LIMIT 1",
            )
            .bind(input.product_id)
            .fetch_optional(&mut *c)
            .await?
        }
    };
    let bom = bom.ok_or_else(|| bad("no bill of materials for that product"))?;
    let lines: Vec<(Uuid, Decimal, Decimal)> = sqlx::query_as(
        "SELECT component_product_id, quantity_per, scrap_percent FROM bom_lines WHERE bom_id = $1",
    )
    .bind(bom)
    .fetch_all(&mut *c)
    .await?;
    for (_, per, scrap) in &lines {
        if required(input.quantity, *per, *scrap).is_zero() {
            return Err(bad("the quantity is too small: a component rounds to 0"));
        }
    }
    let number = next_number(c, company, "production_order", "PRD").await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO production_orders (tenant_id, company_id, number, product_id, bom_id, warehouse_id, quantity_planned, due_date, created_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(company)
    .bind(&number)
    .bind(input.product_id)
    .bind(bom)
    .bind(input.warehouse_id)
    .bind(input.quantity)
    .bind(input.due_date)
    .bind(actor.user_id)
    .fetch_one(&mut *c)
    .await?;
    for (product, per, scrap) in lines {
        sqlx::query(
            "INSERT INTO production_order_components (tenant_id, order_id, product_id, quantity_per, scrap_percent)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4)",
        )
        .bind(id)
        .bind(product)
        .bind(per)
        .bind(scrap)
        .execute(&mut *c)
        .await?;
    }
    actor
        .record(
            c,
            "production_order.created",
            "production_order",
            id,
            json!({ "number": number }),
        )
        .await?;
    // Releasing an order refuses when stock does not cover it (and rolls back), so a shortage can only be reported here,
    // while the order is a draft: tell its creator which components are missing (ADR 0039).
    let short = shortages(c, &ShortageParams { order_id: Some(id) }).await?;
    if !short.is_empty() {
        let skus: Vec<&str> = short.iter().take(3).map(|s| s.sku.as_str()).collect();
        let more = short.len().saturating_sub(3);
        let body = format!(
            "Short of {}{}.",
            skus.join(", "),
            if more > 0 {
                format!(" and {more} more")
            } else {
                String::new()
            }
        );
        let key = format!("shortage:{id}");
        atlas_notifications::notify(
            c,
            actor.user_id,
            &atlas_notifications::Note {
                kind: "production_shortage",
                title: &format!("Production order {number} has a component shortage"),
                body: &body,
                link: &format!("/production-orders/{id}"),
                source_type: "production_order",
                source_id: id,
                dedupe_key: Some(&key),
            },
        )
        .await?;
    }
    order_detail(c, id).await
}

/// Locks the order row and returns it, so concurrent actions on one order queue.
async fn lock_order(c: &mut PgConnection, id: Uuid) -> Result<ProductionOrder, ApiError> {
    sqlx::query("SELECT 1 FROM production_orders WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(ApiError::NotFound("production order"))?;
    get_order(c, id).await
}

/// Closes the order's active reservations.
async fn release_reservations(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    order: Uuid,
) -> Result<(), ApiError> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT r.id FROM production_order_reservations por
           JOIN stock_reservations r ON r.tenant_id = por.tenant_id AND r.id = por.reservation_id
          WHERE por.order_id = $1 AND r.status = 'active'",
    )
    .bind(order)
    .fetch_all(&mut *c)
    .await?;
    for id in ids {
        reservations::release(c, actor, id).await?;
    }
    Ok(())
}

/// Reserves what is still to be consumed (required for the planned quantity minus consumed). Refuses with 409 naming
/// the first component that is not available.
async fn reserve_remaining(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    o: &ProductionOrder,
) -> Result<(), ApiError> {
    let rows: Vec<CompRow> = sqlx::query_as(comp_select!())
        .bind(o.id)
        .fetch_all(&mut *c)
        .await?;
    for r in rows {
        let left = required(o.quantity_planned, r.quantity_per, r.scrap_percent) - r.consumed;
        if left <= Decimal::ZERO {
            continue;
        }
        let res = reservations::create(
            c,
            actor,
            ReservationInput {
                warehouse_id: o.warehouse_id,
                product_id: r.product_id,
                quantity: left,
                reference: format!("Production order {}", o.number),
                needed_by: o.due_date,
            },
        )
        .await
        .map_err(|e| match e {
            ApiError::Conflict(m) => ApiError::Conflict(format!("component {}: {m}", r.sku)),
            e => e,
        })?;
        sqlx::query(
            "INSERT INTO production_order_reservations (tenant_id, order_id, reservation_id)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2)",
        )
        .bind(o.id)
        .bind(res.id)
        .execute(&mut *c)
        .await?;
    }
    Ok(())
}

/// draft -> released, reserving every component. Refused (409, nothing reserved) when any is not available.
pub async fn release_order(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
) -> Result<ProductionOrderDetail, ApiError> {
    let o = lock_order(c, id).await?;
    if o.status != "draft" {
        return Err(ApiError::Conflict(format!(
            "an order in status {} cannot be released",
            o.status
        )));
    }
    sqlx::query("UPDATE production_orders SET status = 'released', released_by = $2, released_at = now() WHERE id = $1")
        .bind(id)
        .bind(actor.user_id)
        .execute(&mut *c)
        .await?;
    reserve_remaining(c, actor, &o).await?;
    actor
        .record(
            c,
            "production_order.released",
            "production_order",
            id,
            json!({ "number": o.number }),
        )
        .await?;
    order_detail(c, id).await
}

/// draft or released -> cancelled; reservations are released. Nothing was moved, so nothing is undone.
pub async fn cancel_order(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
) -> Result<ProductionOrderDetail, ApiError> {
    let o = lock_order(c, id).await?;
    if !["draft", "released"].contains(&o.status.as_str()) {
        return Err(ApiError::Conflict(format!(
            "an order in status {} cannot be cancelled",
            o.status
        )));
    }
    if !o.quantity_produced.is_zero() {
        return Err(ApiError::Conflict("reverse the completions first".into()));
    }
    release_reservations(c, actor, id).await?;
    sqlx::query("UPDATE production_orders SET status = 'cancelled', closed_by = $2, closed_at = now() WHERE id = $1")
        .bind(id)
        .bind(actor.user_id)
        .execute(&mut *c)
        .await?;
    actor
        .record(
            c,
            "production_order.cancelled",
            "production_order",
            id,
            json!({ "number": o.number }),
        )
        .await?;
    order_detail(c, id).await
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CompleteInput {
    /// Produced now: greater than 0, at most 4 decimal places, not more than the open quantity.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "4")]
    pub quantity: Decimal,
    /// Where the finished product is received (same company as the order).
    pub receipt_warehouse_id: Uuid,
}

fn not_enough(sku: &str) -> impl FnOnce(ApiError) -> ApiError + '_ {
    move |e| match e {
        ApiError::Conflict(m) => ApiError::Conflict(format!("{sku}: {m}")),
        e => e,
    }
}

/// Backflush: consumes components for the produced quantity and receives the finished product, all or nothing.
pub async fn complete_order(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    input: CompleteInput,
) -> Result<ProductionOrderDetail, ApiError> {
    check_qty(input.quantity, "quantity")?;
    let o = lock_order(c, id).await?;
    if !["released", "in_progress"].contains(&o.status.as_str()) {
        return Err(ApiError::Conflict(format!(
            "an order in status {} cannot be completed",
            o.status
        )));
    }
    let open = o.quantity_planned - o.quantity_produced;
    if input.quantity > open {
        return Err(ApiError::Conflict(format!(
            "only {} is left to produce",
            open.normalize()
        )));
    }
    if warehouse_company(c, input.receipt_warehouse_id).await? != o.company_id {
        return Err(bad("the receiving warehouse belongs to another company"));
    }
    release_reservations(c, actor, id).await?;
    let seq: i32 = sqlx::query_scalar(
        "SELECT COALESCE(max(seq), 0) + 1 FROM production_completions WHERE order_id = $1",
    )
    .bind(id)
    .fetch_one(&mut *c)
    .await?;
    let completion: Uuid = sqlx::query_scalar(
        "INSERT INTO production_completions (tenant_id, order_id, seq, quantity, receipt_warehouse_id, created_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(id)
    .bind(seq)
    .bind(input.quantity)
    .bind(input.receipt_warehouse_id)
    .bind(actor.user_id)
    .fetch_one(&mut *c)
    .await?;
    let cumulative = o.quantity_produced + input.quantity;
    let rows: Vec<CompRow> = sqlx::query_as(comp_select!())
        .bind(id)
        .fetch_all(&mut *c)
        .await?;
    for r in rows {
        // From the cumulative quantity, so the parts add up to the whole.
        let take =
            (required(cumulative, r.quantity_per, r.scrap_percent) - r.consumed).max(Decimal::ZERO);
        if take.is_zero() {
            continue;
        }
        post(
            c,
            &Posting {
                product_id: r.product_id,
                warehouse_id: o.warehouse_id,
                quantity: -take,
                movement_type: "issue",
                source_type: "production_completion",
                source_id: completion,
                created_by: actor.user_id,
            },
        )
        .await
        .map_err(not_enough(&r.sku))?;
        reservations::ensure_covered(c, r.product_id, o.warehouse_id)
            .await
            .map_err(not_enough(&r.sku))?;
        sqlx::query(
            "INSERT INTO production_completion_lines (tenant_id, completion_id, product_id, quantity)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3)",
        )
        .bind(completion)
        .bind(r.product_id)
        .bind(take)
        .execute(&mut *c)
        .await?;
    }
    // The finished product costs what its components cost at the moment they were issued (no WIP, labour or overhead, ADR 0041).
    let consumed: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(-sum(value), 0) FROM stock_movements
         WHERE source_type = 'production_completion' AND source_id = $1 AND movement_type = 'issue'",
    )
    .bind(completion)
    .fetch_one(&mut *c)
    .await?;
    post_valued(
        c,
        &Posting {
            product_id: o.product_id,
            warehouse_id: input.receipt_warehouse_id,
            quantity: input.quantity,
            movement_type: "receipt",
            source_type: "production_completion",
            source_id: completion,
            created_by: actor.user_id,
        },
        None,
        Cost::Total(consumed),
    )
    .await?;
    let done = cumulative >= o.quantity_planned;
    if done {
        sqlx::query("UPDATE production_orders SET status = 'completed', closed_by = $2, closed_at = now() WHERE id = $1")
            .bind(id)
            .bind(actor.user_id)
            .execute(&mut *c)
            .await?;
    } else {
        sqlx::query("UPDATE production_orders SET status = 'in_progress' WHERE id = $1")
            .bind(id)
            .execute(&mut *c)
            .await?;
        reserve_remaining(c, actor, &o).await?;
    }
    actor
        .record(
            c,
            "production_order.completed",
            "production_order",
            id,
            json!({ "number": o.number, "completion_id": completion, "quantity": input.quantity.to_string(), "finished": done }),
        )
        .await?;
    order_detail(c, id).await
}

/// Undoes one completion with opposite movements. Refused (409) when the finished product is no longer in stock.
pub async fn reverse_completion(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    order_id: Uuid,
    completion_id: Uuid,
    reason: Option<String>,
) -> Result<ProductionOrderDetail, ApiError> {
    let reason = reason
        .map(|r| r.trim().to_owned())
        .filter(|r| !r.is_empty());
    if reason.as_deref().is_some_and(|r| r.chars().count() > 200) {
        return Err(bad("reason is at most 200 characters"));
    }
    let o = lock_order(c, order_id).await?;
    if !["in_progress", "completed"].contains(&o.status.as_str()) {
        return Err(ApiError::Conflict(format!(
            "an order in status {} has nothing to reverse",
            o.status
        )));
    }
    let comp: Option<(Uuid, Decimal, Uuid)> = sqlx::query_as(
        "SELECT id, quantity, receipt_warehouse_id FROM production_completions WHERE id = $1 AND order_id = $2",
    )
    .bind(completion_id)
    .bind(order_id)
    .fetch_optional(&mut *c)
    .await?;
    let (_, quantity, receipt_wh) = comp.ok_or(ApiError::NotFound("completion"))?;
    let reversed: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM production_completion_reversals WHERE completion_id = $1)",
    )
    .bind(completion_id)
    .fetch_one(&mut *c)
    .await?;
    if reversed {
        return Err(ApiError::Conflict(
            "this completion was already reversed".into(),
        ));
    }
    let rid: Uuid = sqlx::query_scalar(
        "INSERT INTO production_completion_reversals (tenant_id, completion_id, reason, created_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3) RETURNING id",
    )
    .bind(completion_id)
    .bind(&reason)
    .bind(actor.user_id)
    .fetch_one(&mut *c)
    .await?;
    release_reservations(c, actor, order_id).await?;
    // Reversal movements carry the cost of the movements they undo (their source is the completion, not the reversal).
    let fg_cost = match original_value(
        c,
        "production_completion",
        completion_id,
        o.product_id,
        receipt_wh,
    )
    .await?
    {
        Some((v, _)) => Cost::Total(v),
        None => Cost::Auto,
    };
    post_valued(
        c,
        &Posting {
            product_id: o.product_id,
            warehouse_id: receipt_wh,
            quantity: -quantity,
            movement_type: "reversal",
            source_type: "production_completion_reversal",
            source_id: rid,
            created_by: actor.user_id,
        },
        None,
        fg_cost,
    )
    .await
    .map_err(|e| match e {
        ApiError::Conflict(_) => {
            ApiError::Conflict("the finished product is no longer in stock to take back".into())
        }
        e => e,
    })?;
    reservations::ensure_covered(c, o.product_id, receipt_wh).await?;
    let lines: Vec<(Uuid, Decimal)> = sqlx::query_as(
        "SELECT product_id, quantity FROM production_completion_lines WHERE completion_id = $1",
    )
    .bind(completion_id)
    .fetch_all(&mut *c)
    .await?;
    for (product, qty) in lines {
        let cost = match original_value(
            c,
            "production_completion",
            completion_id,
            product,
            o.warehouse_id,
        )
        .await?
        {
            Some((v, _)) => Cost::Total(v),
            None => Cost::Auto,
        };
        post_valued(
            c,
            &Posting {
                product_id: product,
                warehouse_id: o.warehouse_id,
                quantity: qty,
                movement_type: "reversal",
                source_type: "production_completion_reversal",
                source_id: rid,
                created_by: actor.user_id,
            },
            None,
            cost,
        )
        .await?;
    }
    let net = o.quantity_produced - quantity;
    let status = if net.is_zero() {
        "released"
    } else {
        "in_progress"
    };
    sqlx::query("UPDATE production_orders SET status = $2, closed_by = NULL, closed_at = NULL WHERE id = $1")
        .bind(order_id)
        .bind(status)
        .execute(&mut *c)
        .await?;
    reserve_remaining(c, actor, &o).await?;
    actor
        .record(
            c,
            "production_order.completion_reversed",
            "production_order",
            order_id,
            json!({ "number": o.number, "completion_id": completion_id }),
        )
        .await?;
    order_detail(c, order_id).await
}

// ---- Shortage report ----

#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ShortageParams {
    pub order_id: Option<Uuid>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ShortageRow {
    pub order_id: Uuid,
    pub order_number: String,
    pub order_status: String,
    pub warehouse_code: String,
    pub product_id: Uuid,
    pub sku: String,
    pub product_name: String,
    pub unit_code: String,
    /// Still to be consumed.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub remaining: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub on_hand: Decimal,
    /// On hand minus other reservations (not this order's own).
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub free: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub shortage: Decimal,
}

#[derive(Debug, sqlx::FromRow)]
struct ShortRaw {
    order_id: Uuid,
    order_number: String,
    order_status: String,
    warehouse_code: String,
    planned: Decimal,
    product_id: Uuid,
    sku: String,
    product_name: String,
    unit_code: String,
    quantity_per: Decimal,
    scrap_percent: Decimal,
    consumed: Decimal,
    on_hand: Decimal,
    reserved_others: Decimal,
}

/// Components of open orders (draft, released, in progress) that are not covered by free stock. Each order is judged alone.
pub async fn shortages(
    c: &mut PgConnection,
    p: &ShortageParams,
) -> Result<Vec<ShortageRow>, ApiError> {
    let raw: Vec<ShortRaw> = sqlx::query_as(
        "SELECT o.id AS order_id, o.number AS order_number, o.status AS order_status, w.code AS warehouse_code, o.quantity_planned AS planned,
                c.product_id, p.sku, p.name AS product_name, u.code AS unit_code, c.quantity_per, c.scrap_percent,
                COALESCE((SELECT sum(l.quantity) FROM production_completion_lines l
                   JOIN production_completions pc ON pc.tenant_id = l.tenant_id AND pc.id = l.completion_id
                  WHERE pc.order_id = o.id AND l.product_id = c.product_id
                    AND NOT EXISTS (SELECT 1 FROM production_completion_reversals r WHERE r.tenant_id = pc.tenant_id AND r.completion_id = pc.id)), 0) AS consumed,
                COALESCE((SELECT sb.quantity FROM stock_balances sb WHERE sb.product_id = c.product_id AND sb.warehouse_id = o.warehouse_id), 0) AS on_hand,
                COALESCE((SELECT sum(r.quantity) FROM stock_reservations r
                  WHERE r.product_id = c.product_id AND r.warehouse_id = o.warehouse_id AND r.status = 'active'
                    AND NOT EXISTS (SELECT 1 FROM production_order_reservations por WHERE por.tenant_id = r.tenant_id AND por.reservation_id = r.id AND por.order_id = o.id)), 0) AS reserved_others
           FROM production_orders o
           JOIN warehouses w ON w.tenant_id = o.tenant_id AND w.id = o.warehouse_id
           JOIN production_order_components c ON c.tenant_id = o.tenant_id AND c.order_id = o.id
           JOIN products p ON p.tenant_id = c.tenant_id AND p.id = c.product_id
           JOIN units_of_measure u ON u.tenant_id = p.tenant_id AND u.id = p.uom_id
          WHERE o.status IN ('draft', 'released', 'in_progress') AND ($1::uuid IS NULL OR o.id = $1)
          ORDER BY o.number, p.sku",
    )
    .bind(p.order_id)
    .fetch_all(c)
    .await?;
    Ok(raw
        .into_iter()
        .filter_map(|r| {
            let remaining = (required(r.planned, r.quantity_per, r.scrap_percent) - r.consumed)
                .max(Decimal::ZERO);
            let free = (r.on_hand - r.reserved_others).max(Decimal::ZERO);
            let shortage = (remaining - free).max(Decimal::ZERO);
            (!shortage.is_zero()).then_some(ShortageRow {
                order_id: r.order_id,
                order_number: r.order_number,
                order_status: r.order_status,
                warehouse_code: r.warehouse_code,
                product_id: r.product_id,
                sku: r.sku,
                product_name: r.product_name,
                unit_code: r.unit_code,
                remaining,
                on_hand: r.on_hand,
                free,
                shortage,
            })
        })
        .collect())
}
