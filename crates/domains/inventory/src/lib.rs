//! Inventory: the stock ledger and its balance projection. `post` is the only way stock changes:
//! it appends an immutable movement and updates the balance in the caller's transaction, so the two
//! can never disagree. Other domains (e.g. goods receipts) call it; nothing edits stock directly.
use atlas_audit::{Actor, Entry};
use atlas_errors::ApiError;
use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

pub mod counts;
pub mod reports;
pub mod reservations;
pub mod transfers;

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

/// Next number for `doc_type` in one company (each company numbers its own documents). The upsert locks
/// the counter row until the caller's transaction ends, so concurrent requests queue and never share a number.
/// Not for legal documents (invoices, journal entries, receipts, payments): those number per fiscal year at posting, ADR 0029.
pub async fn next_number(
    c: &mut PgConnection,
    company_id: Uuid,
    doc_type: &str,
    prefix: &str,
) -> Result<String, ApiError> {
    let n: i64 = sqlx::query_scalar(
        "INSERT INTO document_sequences (tenant_id, company_id, doc_type, last_value)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, 1)
         ON CONFLICT (tenant_id, company_id, doc_type, fiscal_year_id) DO UPDATE SET last_value = document_sequences.last_value + 1
         RETURNING last_value",
    )
    .bind(company_id)
    .bind(doc_type)
    .fetch_one(c)
    .await?;
    Ok(format!("{prefix}-{n:06}"))
}

/// The moment a document dated `on` is booked at (ADR 0038): `None` for today or no date, so a normal document is stamped
/// by the database clock as before; noon UTC for an earlier day, which falls on that calendar day in every time zone from
/// UTC-12 to UTC+11. A future date is a 422. Back-dating moves no rule: stock stays append-only and valued at the average
/// of the day it is booked, and the journal entry of the document lands in the period of that day (which must be open).
pub fn document_time(on: Option<NaiveDate>, what: &str) -> Result<Option<DateTime<Utc>>, ApiError> {
    let Some(day) = on else { return Ok(None) };
    let today = Utc::now().date_naive();
    if day > today {
        return Err(ApiError::Validation(format!(
            "{what} cannot be in the future"
        )));
    }
    if day == today {
        return Ok(None);
    }
    Ok(Some(
        day.and_time(NaiveTime::from_hms_opt(12, 0, 0).expect("noon"))
            .and_utc(),
    ))
}

/// How a movement is valued (ADR 0018, moving average).
pub enum Cost {
    /// Outgoing and incoming stock at the current average; a reversal at the cost of the movements it undoes.
    Auto,
    /// Per unit of the product's unit.
    Unit(Decimal),
    /// The whole movement's value (positive), e.g. a purchase line or the consumed components of a completion.
    Total(Decimal),
}

fn r2(d: Decimal) -> Decimal {
    d.round_dp_with_strategy(2, rust_decimal::RoundingStrategy::MidpointAwayFromZero)
}

/// Absolute value of the non-reversal movements of one source for a product and warehouse, with their quantity.
/// A caller that reverses a document by other means (manufacturing) uses it to pass the original cost.
pub async fn original_value(
    c: &mut PgConnection,
    source_type: &str,
    source_id: Uuid,
    product_id: Uuid,
    warehouse_id: Uuid,
) -> Result<Option<(Decimal, Decimal)>, ApiError> {
    let r: (Option<Decimal>, Option<Decimal>) = sqlx::query_as(
        "SELECT abs(sum(value)), abs(sum(quantity)) FROM stock_movements
         WHERE source_type = $1 AND source_id = $2 AND product_id = $3 AND warehouse_id = $4
           AND movement_type <> 'reversal' AND value IS NOT NULL",
    )
    .bind(source_type)
    .bind(source_id)
    .bind(product_id)
    .bind(warehouse_id)
    .fetch_one(c)
    .await?;
    Ok(match r {
        (Some(v), Some(q)) if !q.is_zero() => Some((v, q)),
        _ => None,
    })
}

/// Appends the movement and applies it to the balance. Stock can never go negative: the balance
/// CHECK rejects it and this returns a conflict.
pub async fn post(c: &mut PgConnection, p: &Posting<'_>) -> Result<Uuid, ApiError> {
    post_with(c, p, None, None).await
}

/// [`post`] with the movement dated `at` (default now) and an optional unit cost. Only opening balances (the data
/// import) need either; the ledger is still append-only.
pub async fn post_with(
    c: &mut PgConnection,
    p: &Posting<'_>,
    at: Option<DateTime<Utc>>,
    unit_cost: Option<Decimal>,
) -> Result<Uuid, ApiError> {
    post_valued(c, p, at, unit_cost.map_or(Cost::Auto, Cost::Unit)).await
}

/// [`post_with`] with an explicit [`Cost`]. Appends the movement with its signed value and moves quantity and value of
/// the balance together, under the balance row's lock, so average cost is always value / quantity.
pub async fn post_valued(
    c: &mut PgConnection,
    p: &Posting<'_>,
    at: Option<DateTime<Utc>>,
    cost: Cost,
) -> Result<Uuid, ApiError> {
    let not_enough = || ApiError::Conflict("not enough stock".into());
    let q = p.quantity;
    let bal: Option<(Decimal, Decimal)> = sqlx::query_as(
        "SELECT quantity, value FROM stock_balances WHERE product_id = $1 AND warehouse_id = $2 FOR UPDATE",
    )
    .bind(p.product_id)
    .bind(p.warehouse_id)
    .fetch_optional(&mut *c)
    .await?;
    let (bq, bv) = bal.unwrap_or_default();
    // Outgoing stock must find a balance to take from.
    if q.is_sign_negative() && (bal.is_none() || bq + q < Decimal::ZERO) {
        return Err(not_enough());
    }
    let average = |units: Decimal| {
        if bq > Decimal::ZERO {
            r2(units * bv / bq)
        } else {
            Decimal::ZERO
        }
    };
    let magnitude = q.abs();
    let mut v = match cost {
        Cost::Total(t) => t,
        Cost::Unit(u) => r2(magnitude * u),
        Cost::Auto if p.movement_type == "reversal" => {
            match original_value(c, p.source_type, p.source_id, p.product_id, p.warehouse_id)
                .await?
            {
                Some((ov, oq)) => r2(magnitude * ov / oq),
                None => average(magnitude),
            }
        }
        Cost::Auto => average(magnitude),
    };
    if q.is_sign_negative() {
        // Never take out more value than is there; emptying the balance takes the rest, so no rounding residue stays.
        v = if bq + q == Decimal::ZERO {
            bv
        } else {
            v.min(bv)
        };
        v = -v;
    }
    let unit_cost = if q.is_zero() {
        Decimal::ZERO
    } else {
        (v.abs() / magnitude).round_dp(4)
    };
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO stock_movements (tenant_id, company_id, product_id, warehouse_id, quantity, movement_type, source_type, source_id, created_by, created_at, unit_cost, value)
         SELECT w.tenant_id, w.company_id, $1, w.id, $3, $4, $5, $6, $7, COALESCE($8, now()), $9, $10 FROM warehouses w WHERE w.id = $2
         RETURNING id",
    )
    .bind(p.product_id)
    .bind(p.warehouse_id)
    .bind(q)
    .bind(p.movement_type)
    .bind(p.source_type)
    .bind(p.source_id)
    .bind(p.created_by)
    .bind(at)
    .bind(unit_cost)
    .bind(v)
    .fetch_optional(&mut *c)
    .await?
    .ok_or_else(|| ApiError::Validation("warehouse does not exist".into()))?;
    // Incoming stock may create the balance row. Outgoing stock updates the one found above.
    let balance = if q.is_sign_negative() {
        sqlx::query(
            "UPDATE stock_balances SET quantity = quantity + $3, value = value + $4, updated_at = now()
             WHERE product_id = $1 AND warehouse_id = $2",
        )
        .bind(p.product_id)
        .bind(p.warehouse_id)
        .bind(q)
        .bind(v)
        .execute(&mut *c)
        .await
        .map(|_| ())
    } else {
        sqlx::query(
            "INSERT INTO stock_balances (tenant_id, company_id, product_id, warehouse_id, quantity, value)
             SELECT w.tenant_id, w.company_id, $1, w.id, $3, $4 FROM warehouses w WHERE w.id = $2
             ON CONFLICT (tenant_id, product_id, warehouse_id)
             DO UPDATE SET quantity = stock_balances.quantity + EXCLUDED.quantity, value = stock_balances.value + EXCLUDED.value, updated_at = now()",
        )
        .bind(p.product_id)
        .bind(p.warehouse_id)
        .bind(q)
        .bind(v)
        .execute(&mut *c)
        .await
        .map(|_| ())
    };
    match balance {
        Ok(()) => {
            // Every stock change, whatever caused it, tells interested parties which pair moved. Same transaction.
            atlas_reliability::enqueue(
                c,
                "stock.moved",
                "stock_movement",
                id,
                serde_json::json!({ "product_id": p.product_id, "warehouse_id": p.warehouse_id, "movement_type": p.movement_type }),
            )
            .await?;
            Ok(id)
        }
        Err(sqlx::Error::Database(e)) if e.code().as_deref() == Some("23514") => Err(not_enough()),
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
    /// Set aside by active reservations; `quantity - reserved` is what is available. Negative available is possible after a count.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub reserved: Decimal,
    pub updated_at: DateTime<Utc>,
}

/// Filters, sorting and paging for `list_balances`. `q` matches product name, SKU or warehouse code.
#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct BalanceListParams {
    pub q: Option<String>,
    /// 1-200, default 25.
    pub limit: Option<i64>,
    /// Default 0.
    pub offset: Option<i64>,
    /// product, warehouse, company or quantity. Default: company, SKU, warehouse.
    pub sort: Option<String>,
    /// asc (default) or desc.
    pub dir: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BalancePage {
    pub items: Vec<Balance>,
    /// Balances matching the search, ignoring paging.
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

/// Balances above zero or ever touched.
pub async fn list_balances(
    c: &mut PgConnection,
    p: &BalanceListParams,
) -> Result<BalancePage, ApiError> {
    let limit = p.limit.unwrap_or(25);
    let offset = p.offset.unwrap_or(0);
    if !(1..=200).contains(&limit) || offset < 0 {
        return Err(ApiError::Validation(
            "limit must be 1-200 and offset 0 or more".into(),
        ));
    }
    let direction = match p.dir.as_deref() {
        None | Some("asc") => "ASC",
        Some("desc") => "DESC",
        Some(_) => return Err(ApiError::Validation("dir must be asc or desc".into())),
    };
    // The ORDER BY comes from this closed list, never from the request text.
    let order = match p.sort.as_deref() {
        None => "co.name, p.sku, w.code".to_string(),
        Some("product") => format!("p.name {direction}, p.sku, w.code"),
        Some("warehouse") => format!("w.code {direction}, p.sku"),
        Some("company") => format!("co.name {direction}, p.sku, w.code"),
        Some("quantity") => format!("b.quantity {direction}, p.sku, w.code"),
        Some(_) => return Err(ApiError::Validation("unknown sort column".into())),
    };
    let pattern = atlas_errors::validate::like_pattern(p.q.as_deref());
    const FROM: &str = "FROM stock_balances b
         JOIN companies co ON co.tenant_id = b.tenant_id AND co.id = b.company_id
         JOIN products p ON p.tenant_id = b.tenant_id AND p.id = b.product_id
         JOIN warehouses w ON w.tenant_id = b.tenant_id AND w.id = b.warehouse_id
         JOIN units_of_measure u ON u.tenant_id = p.tenant_id AND u.id = p.uom_id
         WHERE ($1::text IS NULL OR p.name ILIKE $1 OR p.sku ILIKE $1 OR w.code ILIKE $1)";
    let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) {FROM}")))
        .bind(&pattern)
        .fetch_one(&mut *c)
        .await?;
    // `order` is built only from the closed list above, so the formatted SQL carries no request text.
    let sql = format!(
        "SELECT b.company_id, co.name AS company_name, b.product_id, p.sku, p.name AS product_name, b.warehouse_id, w.code AS warehouse_code,
                u.code AS unit_code, b.quantity,
                COALESCE((SELECT sum(r.quantity) FROM stock_reservations r WHERE r.product_id = b.product_id AND r.warehouse_id = b.warehouse_id AND r.status = 'active'), 0) AS reserved,
                b.updated_at
         {FROM} ORDER BY {order} LIMIT $2 OFFSET $3"
    );
    let items = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(&pattern)
        .bind(limit)
        .bind(offset)
        .fetch_all(&mut *c)
        .await?;
    Ok(BalancePage {
        items,
        total,
        limit,
        offset,
    })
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

/// A reorder point: stock of `product_id` in `warehouse_id` at or below `level` (product unit) needs reordering.
#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ReorderLevel {
    pub warehouse_id: Uuid,
    pub warehouse_code: String,
    pub product_id: Uuid,
    pub sku: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub level: Decimal,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetReorderLevel {
    pub warehouse_id: Uuid,
    pub product_id: Uuid,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub level: Decimal,
}

/// Sets (or changes) a reorder level. Audited, and queues a recheck so raising a level above current stock
/// raises the alert now, not at the next movement.
pub async fn set_reorder_level(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: SetReorderLevel,
) -> Result<ReorderLevel, ApiError> {
    if input.level.is_sign_negative()
        || input.level.scale() > 4
        || input.level >= Decimal::new(1, 0) * Decimal::from(10u64.pow(14))
    {
        return Err(ApiError::Validation(
            "level must be 0 or more, with at most 4 decimal places".into(),
        ));
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO reorder_levels (tenant_id, warehouse_id, product_id, level, updated_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4)
         ON CONFLICT (tenant_id, warehouse_id, product_id)
         DO UPDATE SET level = EXCLUDED.level, updated_by = EXCLUDED.updated_by, updated_at = now()
         RETURNING id",
    )
    .bind(input.warehouse_id)
    .bind(input.product_id)
    .bind(input.level)
    .bind(actor.user_id)
    .fetch_one(&mut *c)
    .await
    .map_err(|e| match e {
        sqlx::Error::Database(d) if d.code().as_deref() == Some("23503") => {
            ApiError::Validation("warehouse or product does not exist".into())
        }
        e => e.into(),
    })?;
    actor
        .record(
            c,
            "reorder_level.set",
            "reorder_level",
            id,
            serde_json::json!({ "warehouse_id": input.warehouse_id, "product_id": input.product_id, "level": input.level.to_string() }),
        )
        .await?;
    atlas_reliability::enqueue(
        c,
        "stock.recheck",
        "reorder_level",
        id,
        serde_json::json!({ "product_id": input.product_id, "warehouse_id": input.warehouse_id }),
    )
    .await?;
    Ok(sqlx::query_as(
        "SELECT l.warehouse_id, w.code AS warehouse_code, l.product_id, p.sku, l.level, l.updated_at
         FROM reorder_levels l
         JOIN warehouses w ON w.tenant_id = l.tenant_id AND w.id = l.warehouse_id
         JOIN products p ON p.tenant_id = l.tenant_id AND p.id = l.product_id
         WHERE l.id = $1",
    )
    .bind(id)
    .fetch_one(c)
    .await?)
}

pub async fn list_reorder_levels(c: &mut PgConnection) -> Result<Vec<ReorderLevel>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT l.warehouse_id, w.code AS warehouse_code, l.product_id, p.sku, l.level, l.updated_at
         FROM reorder_levels l
         JOIN warehouses w ON w.tenant_id = l.tenant_id AND w.id = l.warehouse_id
         JOIN products p ON p.tenant_id = l.tenant_id AND p.id = l.product_id
         ORDER BY p.sku, w.code",
    )
    .fetch_all(c)
    .await?)
}

/// A (warehouse, product) at or below its reorder level right now. Computed from balances and levels, so it is
/// always current, with or without the worker running.
#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct LowStock {
    pub company_id: Uuid,
    pub company_name: String,
    pub warehouse_id: Uuid,
    pub warehouse_code: String,
    pub product_id: Uuid,
    pub sku: String,
    pub product_name: String,
    pub unit_code: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub quantity: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub level: Decimal,
}

pub async fn list_low_stock(c: &mut PgConnection) -> Result<Vec<LowStock>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT w.company_id, co.name AS company_name, w.id AS warehouse_id, w.code AS warehouse_code,
                p.id AS product_id, p.sku, p.name AS product_name, u.code AS unit_code,
                coalesce(b.quantity, 0) AS quantity, l.level
         FROM reorder_levels l
         JOIN warehouses w ON w.tenant_id = l.tenant_id AND w.id = l.warehouse_id
         JOIN companies co ON co.tenant_id = w.tenant_id AND co.id = w.company_id
         JOIN products p ON p.tenant_id = l.tenant_id AND p.id = l.product_id
         JOIN units_of_measure u ON u.tenant_id = p.tenant_id AND u.id = p.uom_id
         LEFT JOIN stock_balances b ON b.tenant_id = l.tenant_id AND b.warehouse_id = l.warehouse_id AND b.product_id = l.product_id
         WHERE coalesce(b.quantity, 0) <= l.level AND p.active
         ORDER BY co.name, p.sku, w.code",
    )
    .fetch_all(c)
    .await?)
}

/// What `recheck` did to the alert for one pair.
#[derive(Debug, PartialEq, Eq)]
pub enum Alert {
    Opened,
    Resolved,
    Unchanged,
}

/// Brings the alert for (warehouse, product) in line with the CURRENT balance and level: opens one if stock is at
/// or below the level and none is open, resolves the open one if not. It reads state instead of applying the
/// event's change, so running it twice, late or out of order gives the same result. The partial unique index
/// `stock_alerts_one_open` guards against concurrent runs. Run it on a tenant transaction.
pub async fn recheck(
    c: &mut PgConnection,
    warehouse_id: Uuid,
    product_id: Uuid,
) -> Result<Alert, ApiError> {
    let state: Option<(Decimal, Decimal)> = sqlx::query_as(
        "SELECT coalesce(b.quantity, 0), l.level
         FROM reorder_levels l
         LEFT JOIN stock_balances b ON b.tenant_id = l.tenant_id AND b.warehouse_id = l.warehouse_id AND b.product_id = l.product_id
         WHERE l.warehouse_id = $1 AND l.product_id = $2",
    )
    .bind(warehouse_id)
    .bind(product_id)
    .fetch_optional(&mut *c)
    .await?;
    let low = state.filter(|(qty, level)| qty <= level);
    let Some((quantity, level)) = low else {
        let resolved: Option<Uuid> = sqlx::query_scalar(
            "UPDATE stock_alerts SET resolved_at = now()
             WHERE warehouse_id = $1 AND product_id = $2 AND resolved_at IS NULL RETURNING id",
        )
        .bind(warehouse_id)
        .bind(product_id)
        .fetch_optional(&mut *c)
        .await?;
        return match resolved {
            Some(id) => {
                system_audit(c, "stock_alert.resolved", id).await?;
                Ok(Alert::Resolved)
            }
            None => Ok(Alert::Unchanged),
        };
    };
    let opened: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO stock_alerts (tenant_id, company_id, warehouse_id, product_id, quantity, level)
         SELECT w.tenant_id, w.company_id, w.id, $2, $3, $4 FROM warehouses w WHERE w.id = $1
         ON CONFLICT (tenant_id, warehouse_id, product_id) WHERE resolved_at IS NULL DO NOTHING
         RETURNING id",
    )
    .bind(warehouse_id)
    .bind(product_id)
    .bind(quantity)
    .bind(level)
    .fetch_optional(&mut *c)
    .await?;
    match opened {
        Some(id) => {
            system_audit(c, "stock_alert.opened", id).await?;
            // The alert opens once per crossing, so this tells storekeepers once per crossing too.
            let (sku, wh): (String, String) = sqlx::query_as(
                "SELECT p.sku, w.code FROM products p, warehouses w WHERE p.id = $1 AND w.id = $2",
            )
            .bind(product_id)
            .bind(warehouse_id)
            .fetch_one(&mut *c)
            .await?;
            atlas_notifications::notify_holders(
                c,
                "reorder_level.write",
                None,
                &[],
                &atlas_notifications::Note {
                    kind: "low_stock",
                    title: &format!("{sku} is at or below its reorder level in {wh}"),
                    body: &format!("On hand {quantity}, reorder level {level}."),
                    link: "/stock",
                    source_type: "stock_alert",
                    source_id: id,
                    dedupe_key: None,
                },
            )
            .await?;
            Ok(Alert::Opened)
        }
        None => Ok(Alert::Unchanged),
    }
}

/// Alert changes are made by the system, not a user, so the audit entry has no actor.
async fn system_audit(c: &mut PgConnection, action: &str, id: Uuid) -> Result<(), ApiError> {
    atlas_audit::record(
        c,
        Entry {
            actor: None,
            action,
            entity_type: "stock_alert",
            entity_id: Some(id),
            request_id: None,
            metadata: serde_json::json!({}),
        },
    )
    .await?;
    Ok(())
}
