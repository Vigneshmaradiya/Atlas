//! Sales orders: draft -> confirmed -> partially_delivered -> delivered, or cancelled before any delivery.
//! Confirming checks the customer's credit limit and can set the stock aside.
use crate::{
    check_refs, clean_header, insert_lines, validate_lines, ListParams, SalesLine, SalesLineInput,
};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use atlas_inventory::reservations::{self, ReservationInput};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

const STATUSES: [&str; 5] = [
    "draft",
    "confirmed",
    "partially_delivered",
    "delivered",
    "cancelled",
];

#[derive(Debug, Deserialize, ToSchema)]
pub struct OrderInput {
    pub customer_id: Uuid,
    /// The warehouse the goods ship from; fixes the company.
    pub warehouse_id: Uuid,
    /// 3-letter code from the catalogue; default is the company's base currency.
    pub currency: Option<String>,
    /// 1 unit of the order currency in base-currency units (ADR 0030); default: the stored rate on or before today.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    pub exchange_rate: Option<Decimal>,
    pub delivery_date: Option<NaiveDate>,
    /// The date of the order (ADR 0038). Default: today. Not in the future (422). Used when the order is created; an edit of a draft keeps it.
    #[serde(default)]
    pub order_date: Option<NaiveDate>,
    pub notes: Option<String>,
    /// Set the stock aside for this order when it is confirmed. Default false.
    pub reserve_stock: Option<bool>,
    pub lines: Vec<SalesLineInput>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ConfirmInput {
    /// Needed to confirm an order that takes the customer over their credit limit; also needs `sales_order.credit_override`. 1-500 characters.
    pub override_reason: Option<String>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct OrderHeader {
    pub id: Uuid,
    pub number: String,
    /// draft, confirmed, partially_delivered, delivered or cancelled.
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
    pub quotation_id: Option<Uuid>,
    pub order_date: NaiveDate,
    pub delivery_date: Option<NaiveDate>,
    pub notes: Option<String>,
    pub reserve_stock: bool,
    pub created_by: Uuid,
    pub confirmed_by: Option<Uuid>,
    pub credit_override_reason: Option<String>,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub total: Decimal,
    /// `total * exchange_rate` in the base currency, rounded to its minor units.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub base_total: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Order {
    #[serde(flatten)]
    pub header: OrderHeader,
    pub lines: Vec<SalesLine>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct OrderPage {
    pub items: Vec<OrderHeader>,
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

macro_rules! select {
    () => {
        "SELECT o.id, o.number, o.status, o.currency, co.base_currency, o.exchange_rate, o.company_id, o.customer_id, cu.name AS customer_name,
                o.warehouse_id, w.code AS warehouse_code, o.quotation_id, o.order_date, o.delivery_date, o.notes,
                o.reserve_stock, o.created_by, o.confirmed_by, o.credit_override_reason,
                t.total, round(t.total * o.exchange_rate, bc.minor_units) AS base_total
           FROM sales_orders o
           JOIN companies co ON co.tenant_id = o.tenant_id AND co.id = o.company_id
           JOIN currencies bc ON bc.code = co.base_currency
           CROSS JOIN LATERAL (SELECT COALESCE(sum(l.line_total), 0) AS total FROM sales_order_lines l WHERE l.sales_order_id = o.id) t
           JOIN customers cu ON cu.tenant_id = o.tenant_id AND cu.id = o.customer_id
           JOIN warehouses w ON w.tenant_id = o.tenant_id AND w.id = o.warehouse_id"
    };
}

pub async fn create(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: OrderInput,
) -> Result<Order, ApiError> {
    validate_lines(&input.lines)?;
    let (currency, notes) = clean_header(input.currency.as_deref(), input.notes.as_deref())?;
    let company = check_refs(c, input.customer_id, input.warehouse_id, &input.lines).await?;
    let (currency, rate) =
        crate::resolve_currency(c, company, currency, input.exchange_rate, None).await?;
    insert(c, actor, company, &input, (&currency, rate), &notes, None).await
}

async fn insert(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    company: Uuid,
    input: &OrderInput,
    (currency, rate): (&str, Decimal),
    notes: &Option<String>,
    quotation_id: Option<Uuid>,
) -> Result<Order, ApiError> {
    atlas_inventory::document_time(input.order_date, "the order date")?; // refuses a future date
    let number = atlas_inventory::next_number(c, company, "sales_order", "SO").await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO sales_orders (tenant_id, number, company_id, customer_id, warehouse_id, quotation_id, currency, delivery_date, notes, reserve_stock, created_by, exchange_rate, order_date)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, COALESCE($12, current_date)) RETURNING id",
    )
    .bind(&number)
    .bind(company)
    .bind(input.customer_id)
    .bind(input.warehouse_id)
    .bind(quotation_id)
    .bind(currency)
    .bind(input.delivery_date)
    .bind(notes)
    .bind(input.reserve_stock.unwrap_or(false))
    .bind(actor.user_id)
    .bind(rate)
    .bind(input.order_date)
    .fetch_one(&mut *c)
    .await?;
    insert_lines(
        c,
        "sales_order_lines",
        "sales_order_id",
        id,
        input.customer_id,
        &input.lines,
    )
    .await?;
    actor
        .record(
            c,
            "sales_order.created",
            "sales_order",
            id,
            json!({ "number": number, "quotation_id": quotation_id, "lines": input.lines.len() }),
        )
        .await?;
    get(c, id).await
}

/// Makes a draft order from an accepted quotation, copying its customer, warehouse, currency and lines. One order per quotation.
pub async fn from_quotation(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    quotation_id: Uuid,
) -> Result<Order, ApiError> {
    let status: String =
        sqlx::query_scalar("SELECT status FROM quotations WHERE id = $1 FOR UPDATE")
            .bind(quotation_id)
            .fetch_optional(&mut *c)
            .await?
            .ok_or(ApiError::NotFound("quotation"))?;
    if status != "accepted" {
        return Err(ApiError::Conflict(format!(
            "a quotation in status {status} cannot become an order"
        )));
    }
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM sales_orders WHERE quotation_id = $1)")
            .bind(quotation_id)
            .fetch_one(&mut *c)
            .await?;
    if exists {
        return Err(ApiError::Conflict(
            "this quotation already has a sales order".into(),
        ));
    }
    let q = crate::quotations::get(c, quotation_id).await?;
    let input = OrderInput {
        customer_id: q.header.customer_id,
        warehouse_id: q.header.warehouse_id,
        currency: Some(q.header.currency.clone()),
        exchange_rate: Some(q.header.exchange_rate),
        delivery_date: None,
        order_date: None,
        notes: q.header.notes.clone(),
        reserve_stock: None,
        lines: q
            .lines
            .iter()
            .map(|l| SalesLineInput {
                product_id: l.product_id,
                quantity: l.quantity,
                unit_price: l.unit_price,
                tax_code_id: l.tax_code_id,
                tax_group_id: l.tax_group_id,
            })
            .collect(),
    };
    let company = check_refs(c, input.customer_id, input.warehouse_id, &input.lines).await?;
    insert(
        c,
        actor,
        company,
        &input,
        (&q.header.currency, q.header.exchange_rate),
        &q.header.notes,
        Some(quotation_id),
    )
    .await
}

pub async fn get(c: &mut PgConnection, id: Uuid) -> Result<Order, ApiError> {
    let header: OrderHeader = sqlx::query_as(concat!(select!(), " WHERE o.id = $1"))
        .bind(id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(ApiError::NotFound("sales order"))?;
    let lines = sqlx::query_as(
        "SELECT l.id, l.line_no, l.product_id, p.sku, p.name AS product_name, u.code AS unit_code,
                l.quantity, l.unit_price, l.line_total, l.tax_code_id, l.tax_group_id, l.tax_inclusive, l.tax_amount, l.delivered_quantity
           FROM sales_order_lines l
           JOIN products p ON p.tenant_id = l.tenant_id AND p.id = l.product_id
           JOIN units_of_measure u ON u.tenant_id = p.tenant_id AND u.id = p.uom_id
          WHERE l.sales_order_id = $1 ORDER BY l.line_no",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    Ok(Order { header, lines })
}

pub async fn list(c: &mut PgConnection, p: &ListParams) -> Result<OrderPage, ApiError> {
    let (pattern, limit, offset) = p.args(&STATUSES)?;
    let filter = "($1::text IS NULL OR o.number ILIKE $1 OR cu.name ILIKE $1) AND ($2::text IS NULL OR o.status = $2)";
    let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT count(*) FROM sales_orders o JOIN customers cu ON cu.tenant_id = o.tenant_id AND cu.id = o.customer_id WHERE {filter}"
    )))
    .bind(&pattern)
    .bind(&p.status)
    .fetch_one(&mut *c)
    .await?;
    let items = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{} WHERE {filter} ORDER BY o.created_at DESC, o.number DESC LIMIT $3 OFFSET $4",
        select!()
    )))
    .bind(&pattern)
    .bind(&p.status)
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *c)
    .await?;
    Ok(OrderPage {
        items,
        total,
        limit,
        offset,
    })
}

/// Locks the order row (first in every sales transaction, so confirm, deliver and reverse never deadlock) and returns its status.
pub(crate) async fn lock(c: &mut PgConnection, id: Uuid) -> Result<String, ApiError> {
    sqlx::query_scalar("SELECT status FROM sales_orders WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(c)
        .await?
        .ok_or(ApiError::NotFound("sales order"))
}

/// Replaces a draft's header and lines.
pub async fn update_draft(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    input: OrderInput,
) -> Result<Order, ApiError> {
    validate_lines(&input.lines)?;
    let (currency, notes) = clean_header(input.currency.as_deref(), input.notes.as_deref())?;
    let status = lock(c, id).await?;
    if status != "draft" {
        return Err(ApiError::Conflict(format!(
            "an order in status {status} cannot be edited"
        )));
    }
    let company = check_refs(c, input.customer_id, input.warehouse_id, &input.lines).await?;
    let current: Uuid = sqlx::query_scalar("SELECT company_id FROM sales_orders WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *c)
        .await?;
    if current != company {
        return Err(ApiError::Validation(
            "the warehouse must belong to the order's company".into(),
        ));
    }
    let stored: (String, Decimal) =
        sqlx::query_as("SELECT currency, exchange_rate FROM sales_orders WHERE id = $1")
            .bind(id)
            .fetch_one(&mut *c)
            .await?;
    let (currency, rate) =
        crate::resolve_currency(c, company, currency, input.exchange_rate, Some(stored)).await?;
    sqlx::query("DELETE FROM sales_order_lines WHERE sales_order_id = $1")
        .bind(id)
        .execute(&mut *c)
        .await?;
    sqlx::query(
        "UPDATE sales_orders SET customer_id = $2, warehouse_id = $3, currency = $4, delivery_date = $5, notes = $6,
                reserve_stock = $7, exchange_rate = $8, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(input.customer_id)
    .bind(input.warehouse_id)
    .bind(&currency)
    .bind(input.delivery_date)
    .bind(&notes)
    .bind(input.reserve_stock.unwrap_or(false))
    .bind(rate)
    .execute(&mut *c)
    .await?;
    insert_lines(
        c,
        "sales_order_lines",
        "sales_order_id",
        id,
        input.customer_id,
        &input.lines,
    )
    .await?;
    actor
        .record(
            c,
            "sales_order.updated",
            "sales_order",
            id,
            json!({ "lines": input.lines.len() }),
        )
        .await?;
    get(c, id).await
}

/// draft -> confirmed. Refuses (409) when the customer's open undelivered orders plus this one exceed their credit limit,
/// unless the caller has a reason and the override permission (the API checks that). Optionally reserves the stock.
pub async fn confirm(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    input: ConfirmInput,
) -> Result<Order, ApiError> {
    let status = lock(c, id).await?;
    if status != "draft" {
        return Err(ApiError::Conflict(format!(
            "an order in status {status} cannot be confirmed"
        )));
    }
    let reason = input
        .override_reason
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty());
    if reason.is_some_and(|r| r.chars().count() > 500) {
        return Err(crate::bad(
            "the override reason must be at most 500 characters",
        ));
    }
    let (customer_id, currency, number, warehouse_id, reserve, needed_by): (Uuid, String, String, Uuid, bool, Option<NaiveDate>) =
        sqlx::query_as("SELECT customer_id, currency, number, warehouse_id, reserve_stock, delivery_date FROM sales_orders WHERE id = $1")
            .bind(id)
            .fetch_one(&mut *c)
            .await?;
    // Locking the customer makes two simultaneous confirmations queue, so both cannot pass the same headroom.
    let (limit, active): (Option<Decimal>, bool) =
        sqlx::query_as("SELECT credit_limit, active FROM customers WHERE id = $1 FOR UPDATE")
            .bind(customer_id)
            .fetch_one(&mut *c)
            .await?;
    if !active {
        return Err(ApiError::Conflict("the customer is inactive".into()));
    }
    let total: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(sum(line_total), 0) FROM sales_order_lines WHERE sales_order_id = $1",
    )
    .bind(id)
    .fetch_one(&mut *c)
    .await?;
    // Open value = what is still to be delivered on this customer's other live orders, in the same currency.
    let open: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(sum(round((l.quantity - l.delivered_quantity) * l.unit_price, 2)), 0)
           FROM sales_order_lines l JOIN sales_orders o ON o.tenant_id = l.tenant_id AND o.id = l.sales_order_id
          WHERE o.customer_id = $1 AND o.currency = $2 AND o.id <> $3 AND o.status IN ('confirmed', 'partially_delivered')",
    )
    .bind(customer_id)
    .bind(&currency)
    .bind(id)
    .fetch_one(&mut *c)
    .await?;
    let mut overridden = None;
    if let Some(limit) = limit.filter(|l| open + total > *l) {
        match reason {
            None => {
                return Err(ApiError::Conflict(format!(
                    "this order would take the customer to {} against a credit limit of {}",
                    (open + total).normalize(),
                    limit.normalize()
                )))
            }
            Some(r) => overridden = Some(r.to_owned()),
        }
    }
    sqlx::query(
        "UPDATE sales_orders SET status = 'confirmed', confirmed_by = $2, confirmed_at = now(), credit_override_reason = $3, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(actor.user_id)
    .bind(&overridden)
    .execute(&mut *c)
    .await?;
    if reserve {
        let lines: Vec<(Uuid, i32, Uuid, Decimal)> = sqlx::query_as(
            "SELECT id, line_no, product_id, quantity FROM sales_order_lines WHERE sales_order_id = $1 ORDER BY line_no",
        )
        .bind(id)
        .fetch_all(&mut *c)
        .await?;
        for (line_id, line_no, product_id, quantity) in lines {
            let r = reservations::create(
                c,
                actor,
                ReservationInput {
                    warehouse_id,
                    product_id,
                    quantity,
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
    actor
        .record(
            c,
            "sales_order.confirmed",
            "sales_order",
            id,
            json!({ "total": total.to_string(), "open_before": open.to_string(), "credit_override_reason": overridden, "reserved": reserve }),
        )
        .await?;
    get(c, id).await
}

/// Releases the active reservation on a line, if it has one. Nothing was posted, so nothing is undone.
pub(crate) async fn release_line(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    line_id: Uuid,
    reservation_id: Option<Uuid>,
) -> Result<(), ApiError> {
    if let Some(r) = reservation_id {
        reservations::release(c, actor, r).await?;
        sqlx::query("UPDATE sales_order_lines SET reservation_id = NULL WHERE id = $1")
            .bind(line_id)
            .execute(&mut *c)
            .await?;
    }
    Ok(())
}

/// draft or confirmed (nothing delivered yet) -> cancelled; releases any reservations.
pub async fn cancel(c: &mut PgConnection, actor: &Actor<'_>, id: Uuid) -> Result<Order, ApiError> {
    let status = lock(c, id).await?;
    if status != "draft" && status != "confirmed" {
        return Err(ApiError::Conflict(format!(
            "an order in status {status} cannot be cancelled; reverse its deliveries first"
        )));
    }
    let lines: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, reservation_id FROM sales_order_lines WHERE sales_order_id = $1",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    for (line_id, reservation) in lines {
        release_line(c, actor, line_id, reservation).await?;
    }
    sqlx::query("UPDATE sales_orders SET status = 'cancelled', updated_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *c)
        .await?;
    actor
        .record(
            c,
            "sales_order.cancelled",
            "sales_order",
            id,
            json!({ "from": status }),
        )
        .await?;
    get(c, id).await
}
