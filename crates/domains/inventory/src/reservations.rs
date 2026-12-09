//! Stock reservations and issues (ADR 0025): set stock aside for a purpose, then issue it out when it is used.
use crate::{next_number, post, Posting};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

const STATUSES: [&str; 3] = ["active", "fulfilled", "released"];

fn bad(m: impl Into<String>) -> ApiError {
    ApiError::Validation(m.into())
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ReservationInput {
    pub warehouse_id: Uuid,
    pub product_id: Uuid,
    /// Greater than 0, at most 4 decimal places, in the product's own unit. A string, e.g. `"12.5"`.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "12.5")]
    pub quantity: Decimal,
    /// What it is for, 1-200 characters.
    pub reference: String,
    pub needed_by: Option<NaiveDate>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Reservation {
    pub id: Uuid,
    pub number: String,
    /// active, fulfilled or released.
    pub status: String,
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
    pub reference: String,
    pub needed_by: Option<NaiveDate>,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub closed_by: Option<Uuid>,
    pub closed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReservationPage {
    pub items: Vec<Reservation>,
    /// All reservations matching the filters, ignoring paging.
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListParams {
    /// Matches the number, reference or product SKU (case-insensitive).
    pub q: Option<String>,
    /// active, fulfilled or released.
    pub status: Option<String>,
    /// 1-200, default 25.
    pub limit: Option<i64>,
    /// Default 0.
    pub offset: Option<i64>,
}

macro_rules! select {
    () => {
        "SELECT r.id, r.number, r.status, r.company_id, co.name AS company_name, r.warehouse_id, w.code AS warehouse_code,
                r.product_id, p.sku, p.name AS product_name, u.code AS unit_code, r.quantity, r.reference, r.needed_by,
                r.created_by, r.created_at, r.closed_by, r.closed_at
           FROM stock_reservations r
           JOIN companies co ON co.tenant_id = r.tenant_id AND co.id = r.company_id
           JOIN warehouses w ON w.tenant_id = r.tenant_id AND w.id = r.warehouse_id
           JOIN products p ON p.tenant_id = r.tenant_id AND p.id = r.product_id
           JOIN units_of_measure u ON u.tenant_id = p.tenant_id AND u.id = p.uom_id"
    };
}

/// Active reservations of one product in one warehouse.
pub async fn reserved(
    c: &mut PgConnection,
    product_id: Uuid,
    warehouse_id: Uuid,
) -> Result<Decimal, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(sum(quantity), 0) FROM stock_reservations WHERE product_id = $1 AND warehouse_id = $2 AND status = 'active'",
    )
    .bind(product_id)
    .bind(warehouse_id)
    .fetch_one(c)
    .await?)
}

/// Refuses (409) when the warehouse holds less than is reserved there. Called after a movement that takes stock out.
pub async fn ensure_covered(
    c: &mut PgConnection,
    product_id: Uuid,
    warehouse_id: Uuid,
) -> Result<(), ApiError> {
    let reserved = reserved(c, product_id, warehouse_id).await?;
    if reserved.is_zero() {
        return Ok(());
    }
    let on_hand: Decimal = sqlx::query_scalar("SELECT COALESCE((SELECT quantity FROM stock_balances WHERE product_id = $1 AND warehouse_id = $2), 0)")
        .bind(product_id)
        .bind(warehouse_id)
        .fetch_one(c)
        .await?;
    if on_hand < reserved {
        return Err(ApiError::Conflict(
            "that would leave less stock than is reserved there".into(),
        ));
    }
    Ok(())
}

pub async fn create(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: ReservationInput,
) -> Result<Reservation, ApiError> {
    let limit = Decimal::from(1_000_000_000_000_i64);
    if input.quantity <= Decimal::ZERO
        || input.quantity >= limit
        || input.quantity.normalize().scale() > 4
    {
        return Err(bad(
            "quantity must be greater than 0 with at most 4 decimal places",
        ));
    }
    let reference = input.reference.trim().to_owned();
    if reference.is_empty() || reference.chars().count() > 200 {
        return Err(bad("give a reference of 1-200 characters"));
    }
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
    let active: Option<bool> = sqlx::query_scalar("SELECT active FROM products WHERE id = $1")
        .bind(input.product_id)
        .fetch_optional(&mut *c)
        .await?;
    if active != Some(true) {
        return Err(bad("product does not exist or is inactive"));
    }
    // Lock the balance row so two reservations cannot both claim the last pieces.
    let on_hand: Option<Decimal> = sqlx::query_scalar("SELECT quantity FROM stock_balances WHERE product_id = $1 AND warehouse_id = $2 FOR UPDATE")
        .bind(input.product_id)
        .bind(input.warehouse_id)
        .fetch_optional(&mut *c)
        .await?;
    let available =
        on_hand.unwrap_or_default() - reserved(c, input.product_id, input.warehouse_id).await?;
    if input.quantity > available {
        return Err(ApiError::Conflict(format!(
            "only {} is available to reserve",
            available.max(Decimal::ZERO).normalize()
        )));
    }
    let number = next_number(c, company, "stock_reservation", "RS").await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO stock_reservations (tenant_id, number, company_id, warehouse_id, product_id, quantity, reference, needed_by, created_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(&number)
    .bind(company)
    .bind(input.warehouse_id)
    .bind(input.product_id)
    .bind(input.quantity)
    .bind(&reference)
    .bind(input.needed_by)
    .bind(actor.user_id)
    .fetch_one(&mut *c)
    .await?;
    actor
        .record(
            c,
            "stock_reservation.created",
            "stock_reservation",
            id,
            json!({ "number": number }),
        )
        .await?;
    get(c, id).await
}

pub async fn get(c: &mut PgConnection, id: Uuid) -> Result<Reservation, ApiError> {
    sqlx::query_as(concat!(select!(), " WHERE r.id = $1"))
        .bind(id)
        .fetch_optional(c)
        .await?
        .ok_or(ApiError::NotFound("stock reservation"))
}

pub async fn list(c: &mut PgConnection, p: &ListParams) -> Result<ReservationPage, ApiError> {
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
        "SELECT count(*) FROM stock_reservations r JOIN products p ON p.tenant_id = r.tenant_id AND p.id = r.product_id
          WHERE ($1::text IS NULL OR r.number ILIKE $1 OR r.reference ILIKE $1 OR p.sku ILIKE $1) AND ($2::text IS NULL OR r.status = $2)",
    )
    .bind(&pattern)
    .bind(&p.status)
    .fetch_one(&mut *c)
    .await?;
    let items = sqlx::query_as(concat!(
        select!(),
        " WHERE ($1::text IS NULL OR r.number ILIKE $1 OR r.reference ILIKE $1 OR p.sku ILIKE $1) AND ($2::text IS NULL OR r.status = $2)
          ORDER BY r.created_at DESC, r.number DESC LIMIT $3 OFFSET $4"
    ))
    .bind(&pattern)
    .bind(&p.status)
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *c)
    .await?;
    Ok(ReservationPage {
        items,
        total,
        limit,
        offset,
    })
}

async fn lock_active(
    c: &mut PgConnection,
    id: Uuid,
    action: &str,
) -> Result<Reservation, ApiError> {
    let status: String =
        sqlx::query_scalar("SELECT status FROM stock_reservations WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *c)
            .await?
            .ok_or(ApiError::NotFound("stock reservation"))?;
    if status != "active" {
        return Err(ApiError::Conflict(format!(
            "a reservation in status {status} cannot be {action}"
        )));
    }
    get(c, id).await
}

/// active -> released. Nothing was posted, so nothing is undone.
pub async fn release(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
) -> Result<Reservation, ApiError> {
    lock_active(c, id, "released").await?;
    sqlx::query("UPDATE stock_reservations SET status = 'released', closed_by = $2, closed_at = now() WHERE id = $1")
        .bind(id)
        .bind(actor.user_id)
        .execute(&mut *c)
        .await?;
    actor
        .record(
            c,
            "stock_reservation.released",
            "stock_reservation",
            id,
            json!({}),
        )
        .await?;
    get(c, id).await
}

/// active -> fulfilled: issues the reserved quantity out of the warehouse and closes the reservation, all or nothing.
pub async fn fulfil(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
) -> Result<Reservation, ApiError> {
    let r = lock_active(c, id, "fulfilled").await?;
    // Closed first, so its own quantity no longer counts as reserved when coverage is checked after the issue.
    sqlx::query("UPDATE stock_reservations SET status = 'fulfilled', closed_by = $2, closed_at = now() WHERE id = $1")
        .bind(id)
        .bind(actor.user_id)
        .execute(&mut *c)
        .await?;
    post(
        c,
        &Posting {
            product_id: r.product_id,
            warehouse_id: r.warehouse_id,
            quantity: -r.quantity,
            movement_type: "issue",
            source_type: "stock_reservation",
            source_id: id,
            created_by: actor.user_id,
        },
    )
    .await
    .map_err(|e| match e {
        ApiError::Conflict(_) => {
            ApiError::Conflict("not enough stock on hand to issue this reservation".into())
        }
        other => other,
    })?;
    ensure_covered(c, r.product_id, r.warehouse_id).await?;
    actor
        .record(
            c,
            "stock_reservation.fulfilled",
            "stock_reservation",
            id,
            json!({ "number": r.number }),
        )
        .await?;
    get(c, id).await
}
