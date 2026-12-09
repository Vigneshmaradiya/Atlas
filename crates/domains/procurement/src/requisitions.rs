//! Purchase requisitions (ADR 0021): an internal request to buy, approved by someone else, then converted into a draft
//! purchase order through the order's own `create`, so the order's rules are never copied.
use crate::{bad, create, next_number, NewLine, PurchaseOrder, PurchaseOrderInput, MAX_LINES};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

const STATUSES: [&str; 6] = [
    "draft",
    "submitted",
    "approved",
    "rejected",
    "converted",
    "cancelled",
];

#[derive(Debug, Deserialize, ToSchema)]
pub struct RequisitionLineInput {
    pub product_id: Uuid,
    /// Greater than 0, at most 4 decimal places, in the product's own unit. A string, e.g. `"12.5"`.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "12.5")]
    pub quantity: Decimal,
    pub notes: Option<String>,
}

/// The editable content of a requisition (used to create one and to replace a draft's content).
#[derive(Debug, Deserialize, ToSchema)]
pub struct RequisitionInput {
    /// Where the goods are needed; the requisition's company is the warehouse's company.
    pub warehouse_id: Uuid,
    pub needed_by: Option<NaiveDate>,
    /// Why it is needed, up to 500 characters.
    pub reason: Option<String>,
    /// 1-200 lines, one per product.
    pub lines: Vec<RequisitionLineInput>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct RequisitionHeader {
    pub id: Uuid,
    pub number: String,
    /// draft, submitted, approved, rejected, converted or cancelled.
    pub status: String,
    pub company_id: Uuid,
    pub company_name: String,
    pub warehouse_id: Uuid,
    pub warehouse_code: String,
    pub needed_by: Option<NaiveDate>,
    pub reason: Option<String>,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub submitted_at: Option<DateTime<Utc>>,
    pub decided_by: Option<Uuid>,
    pub decided_at: Option<DateTime<Utc>>,
    /// Required when rejected.
    pub decision_reason: Option<String>,
    /// Set while converted: the draft order made from it.
    pub purchase_order_id: Option<Uuid>,
    pub purchase_order_number: Option<String>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct RequisitionLine {
    pub id: Uuid,
    pub line_no: i32,
    pub product_id: Uuid,
    pub sku: String,
    pub product_name: String,
    pub unit_code: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub quantity: Decimal,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Requisition {
    #[serde(flatten)]
    pub header: RequisitionHeader,
    pub lines: Vec<RequisitionLine>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct RequisitionSummary {
    pub id: Uuid,
    pub number: String,
    pub status: String,
    pub company_name: String,
    pub warehouse_code: String,
    pub needed_by: Option<NaiveDate>,
    pub created_at: DateTime<Utc>,
    pub line_count: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RequisitionPage {
    pub items: Vec<RequisitionSummary>,
    /// All requisitions matching the filters, ignoring paging.
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListParams {
    /// Matches the number (case-insensitive).
    pub q: Option<String>,
    /// draft, submitted, approved, rejected, converted or cancelled.
    pub status: Option<String>,
    /// 1-200, default 25.
    pub limit: Option<i64>,
    /// Default 0.
    pub offset: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct Rejection {
    /// Why it is rejected, shown to the requester. 1-500 characters.
    pub reason: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PriceInput {
    pub requisition_line_id: Uuid,
    /// 0 or more, at most 4 decimal places, in the order's currency.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "99.95")]
    pub unit_price: Decimal,
    #[serde(default, with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>, example = "18")]
    pub tax_rate: Option<Decimal>,
    /// Values of the order line's custom fields; a required field must be given here.
    #[schema(value_type = Option<std::collections::HashMap<String, serde_json::Value>>)]
    pub extensions: Option<serde_json::Map<String, serde_json::Value>>,
}

/// What a requisition does not know and the order needs.
#[derive(Debug, Deserialize, ToSchema)]
pub struct ConvertInput {
    pub supplier_id: Uuid,
    /// 3-letter code, default INR.
    pub currency: Option<String>,
    pub expected_date: Option<NaiveDate>,
    pub notes: Option<String>,
    /// Values of the order's custom fields (ADR 0014); a required field must be given here.
    #[schema(value_type = Option<std::collections::HashMap<String, serde_json::Value>>)]
    pub extensions: Option<serde_json::Map<String, serde_json::Value>>,
    /// A price for every line.
    pub prices: Vec<PriceInput>,
}

fn check(input: &RequisitionInput) -> Result<(Option<String>, Vec<Option<String>>), ApiError> {
    if input.lines.is_empty() || input.lines.len() > MAX_LINES {
        return Err(bad(format!("a requisition needs 1-{MAX_LINES} lines")));
    }
    let limit = Decimal::from(1_000_000_000_000_i64);
    let mut seen = std::collections::HashSet::new();
    let mut line_notes = Vec::with_capacity(input.lines.len());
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
        let note = l.notes.as_deref().map(str::trim).filter(|s| !s.is_empty());
        if note.is_some_and(|s| s.chars().count() > 200) {
            return Err(bad(format!("line {n}: note is at most 200 characters")));
        }
        line_notes.push(note.map(str::to_owned));
    }
    let reason = input
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if reason.is_some_and(|s| s.chars().count() > 500) {
        return Err(bad("reason is at most 500 characters"));
    }
    Ok((reason.map(str::to_owned), line_notes))
}

/// The warehouse's company, after checking the warehouse and every product exist (RLS hides other tenants') and are active.
async fn check_references(
    c: &mut PgConnection,
    input: &RequisitionInput,
) -> Result<Uuid, ApiError> {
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
    let ids: Vec<Uuid> = input.lines.iter().map(|l| l.product_id).collect();
    let ok: i64 = sqlx::query_scalar("SELECT count(*) FROM products WHERE id = ANY($1) AND active")
        .bind(&ids)
        .fetch_one(&mut *c)
        .await?;
    if ok as usize != ids.len() {
        return Err(bad("one or more products do not exist or are inactive"));
    }
    Ok(company)
}

async fn insert_lines(
    c: &mut PgConnection,
    id: Uuid,
    input: &RequisitionInput,
    notes: &[Option<String>],
) -> Result<(), ApiError> {
    for (i, l) in input.lines.iter().enumerate() {
        sqlx::query(
            "INSERT INTO purchase_requisition_lines (tenant_id, requisition_id, line_no, product_id, quantity, notes)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5)",
        )
        .bind(id)
        .bind(i as i32 + 1)
        .bind(l.product_id)
        .bind(l.quantity)
        .bind(&notes[i])
        .execute(&mut *c)
        .await?;
    }
    Ok(())
}

pub async fn create_requisition(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: RequisitionInput,
) -> Result<Requisition, ApiError> {
    let (reason, notes) = check(&input)?;
    let company = check_references(c, &input).await?;
    let number = next_number(c, company, "purchase_requisition", "PR").await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO purchase_requisitions (tenant_id, number, company_id, warehouse_id, needed_by, reason, created_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(&number)
    .bind(company)
    .bind(input.warehouse_id)
    .bind(input.needed_by)
    .bind(&reason)
    .bind(actor.user_id)
    .fetch_one(&mut *c)
    .await?;
    insert_lines(c, id, &input, &notes).await?;
    actor
        .record(
            c,
            "purchase_requisition.created",
            "purchase_requisition",
            id,
            json!({ "number": number, "lines": input.lines.len() }),
        )
        .await?;
    get(c, id).await
}

pub async fn get(c: &mut PgConnection, id: Uuid) -> Result<Requisition, ApiError> {
    let header: RequisitionHeader = sqlx::query_as(
        "SELECT r.id, r.number, r.status, r.company_id, co.name AS company_name, r.warehouse_id, w.code AS warehouse_code,
                r.needed_by, r.reason, r.created_by, r.created_at, r.submitted_at, r.decided_by, r.decided_at, r.decision_reason,
                r.purchase_order_id, po.number AS purchase_order_number
           FROM purchase_requisitions r
           JOIN companies co ON co.tenant_id = r.tenant_id AND co.id = r.company_id
           JOIN warehouses w ON w.tenant_id = r.tenant_id AND w.id = r.warehouse_id
           LEFT JOIN purchase_orders po ON po.tenant_id = r.tenant_id AND po.id = r.purchase_order_id
          WHERE r.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or(ApiError::NotFound("purchase requisition"))?;
    let lines: Vec<RequisitionLine> = sqlx::query_as(
        "SELECT l.id, l.line_no, l.product_id, p.sku, p.name AS product_name, u.code AS unit_code, l.quantity, l.notes
           FROM purchase_requisition_lines l
           JOIN products p ON p.tenant_id = l.tenant_id AND p.id = l.product_id
           JOIN units_of_measure u ON u.tenant_id = p.tenant_id AND u.id = p.uom_id
          WHERE l.requisition_id = $1 ORDER BY l.line_no",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    Ok(Requisition { header, lines })
}

pub async fn list(c: &mut PgConnection, p: &ListParams) -> Result<RequisitionPage, ApiError> {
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
        "SELECT count(*) FROM purchase_requisitions r
          WHERE ($1::text IS NULL OR r.number ILIKE $1) AND ($2::text IS NULL OR r.status = $2)",
    )
    .bind(&pattern)
    .bind(&p.status)
    .fetch_one(&mut *c)
    .await?;
    let items = sqlx::query_as(
        "SELECT r.id, r.number, r.status, co.name AS company_name, w.code AS warehouse_code, r.needed_by, r.created_at,
                (SELECT count(*) FROM purchase_requisition_lines l WHERE l.requisition_id = r.id) AS line_count
           FROM purchase_requisitions r
           JOIN companies co ON co.tenant_id = r.tenant_id AND co.id = r.company_id
           JOIN warehouses w ON w.tenant_id = r.tenant_id AND w.id = r.warehouse_id
          WHERE ($1::text IS NULL OR r.number ILIKE $1) AND ($2::text IS NULL OR r.status = $2)
          ORDER BY r.created_at DESC, r.number DESC LIMIT $3 OFFSET $4",
    )
    .bind(&pattern)
    .bind(&p.status)
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *c)
    .await?;
    Ok(RequisitionPage {
        items,
        total,
        limit,
        offset,
    })
}

/// Locks the row (so edits and status moves on one requisition queue up) and returns its status and creator.
async fn lock(c: &mut PgConnection, id: Uuid) -> Result<(String, Uuid), ApiError> {
    sqlx::query_as("SELECT status, created_by FROM purchase_requisitions WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(c)
        .await?
        .ok_or(ApiError::NotFound("purchase requisition"))
}

fn not_now(action: &str, status: &str) -> ApiError {
    ApiError::Conflict(format!(
        "a requisition in status {status} cannot be {action}"
    ))
}

/// Replaces a draft's content (header fields and all lines).
pub async fn update_draft(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    input: RequisitionInput,
) -> Result<Requisition, ApiError> {
    let (reason, notes) = check(&input)?;
    let (status, _) = lock(c, id).await?;
    if status != "draft" {
        return Err(not_now("edited", &status));
    }
    let company = check_references(c, &input).await?;
    sqlx::query("UPDATE purchase_requisitions SET company_id = $2, warehouse_id = $3, needed_by = $4, reason = $5, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(company)
        .bind(input.warehouse_id)
        .bind(input.needed_by)
        .bind(&reason)
        .execute(&mut *c)
        .await?;
    sqlx::query("DELETE FROM purchase_requisition_lines WHERE requisition_id = $1")
        .bind(id)
        .execute(&mut *c)
        .await?;
    insert_lines(c, id, &input, &notes).await?;
    actor
        .record(
            c,
            "purchase_requisition.updated",
            "purchase_requisition",
            id,
            json!({ "lines": input.lines.len() }),
        )
        .await?;
    get(c, id).await
}

async fn move_to(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    sql: &'static str,
    action: &str,
    meta: serde_json::Value,
) -> Result<Requisition, ApiError> {
    sqlx::query(sql)
        .bind(id)
        .bind(actor.user_id)
        .execute(&mut *c)
        .await?;
    actor
        .record(c, action, "purchase_requisition", id, meta)
        .await?;
    get(c, id).await
}

/// draft -> submitted: asks for approval. Only the creator submits their own draft.
pub async fn submit(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
) -> Result<Requisition, ApiError> {
    let (status, creator) = lock(c, id).await?;
    if status != "draft" {
        return Err(not_now("submitted", &status));
    }
    if creator != actor.user_id {
        return Err(ApiError::Conflict(
            "only the person who created a requisition can submit it".into(),
        ));
    }
    move_to(c, actor, id, "UPDATE purchase_requisitions SET status = 'submitted', submitted_at = now(), updated_at = now() WHERE id = $1 AND $2 = created_by", "purchase_requisition.submitted", json!({})).await
}

/// submitted -> approved. The creator cannot approve their own requisition (segregation of duties). The caller has
/// already checked `requisition.approve`.
pub async fn approve(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
) -> Result<Requisition, ApiError> {
    let (status, creator) = lock(c, id).await?;
    if status != "submitted" {
        return Err(not_now("approved", &status));
    }
    if creator == actor.user_id {
        return Err(ApiError::Conflict(
            "segregation of duties: you cannot approve your own requisition".into(),
        ));
    }
    move_to(c, actor, id, "UPDATE purchase_requisitions SET status = 'approved', decided_by = $2, decided_at = now(), updated_at = now() WHERE id = $1", "purchase_requisition.approved", json!({})).await
}

/// submitted -> rejected, with a reason. Same eligibility as approving.
pub async fn reject(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    input: Rejection,
) -> Result<Requisition, ApiError> {
    let reason = input.reason.trim().to_owned();
    if reason.is_empty() || reason.chars().count() > 500 {
        return Err(bad("give a reason of 1-500 characters"));
    }
    let (status, creator) = lock(c, id).await?;
    if status != "submitted" {
        return Err(not_now("rejected", &status));
    }
    if creator == actor.user_id {
        return Err(ApiError::Conflict(
            "segregation of duties: you cannot reject your own requisition".into(),
        ));
    }
    sqlx::query("UPDATE purchase_requisitions SET status = 'rejected', decided_by = $2, decided_at = now(), decision_reason = $3, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(actor.user_id)
        .bind(&reason)
        .execute(&mut *c)
        .await?;
    actor
        .record(
            c,
            "purchase_requisition.rejected",
            "purchase_requisition",
            id,
            json!({ "reason": reason }),
        )
        .await?;
    get(c, id).await
}

/// draft, submitted or approved -> cancelled. The creator may withdraw their own; anyone who may approve may cancel any.
/// (The caller decides which of the two applies and passes `any`.)
pub async fn cancel(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    any: bool,
) -> Result<Requisition, ApiError> {
    let (status, creator) = lock(c, id).await?;
    if !["draft", "submitted", "approved"].contains(&status.as_str()) {
        return Err(not_now("cancelled", &status));
    }
    if creator != actor.user_id && !any {
        return Err(ApiError::Conflict(
            "only the person who created a requisition can cancel it".into(),
        ));
    }
    move_to(c, actor, id, "UPDATE purchase_requisitions SET status = 'cancelled', updated_at = now() WHERE id = $1 AND $2 IS NOT NULL", "purchase_requisition.cancelled", json!({ "from": status })).await
}

/// approved -> converted: makes ONE draft purchase order from the whole requisition, through the order's own `create`.
/// The row is locked and moved in the same transaction, so a second conversion is refused.
pub async fn convert(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    input: ConvertInput,
) -> Result<PurchaseOrder, ApiError> {
    let (status, _) = lock(c, id).await?;
    if status != "approved" {
        return Err(not_now("converted", &status));
    }
    let req = get(c, id).await?;
    let mut lines = Vec::with_capacity(req.lines.len());
    for l in &req.lines {
        let mut price = input
            .prices
            .iter()
            .filter(|p| p.requisition_line_id == l.id);
        let (Some(p), None) = (price.next(), price.next()) else {
            return Err(bad(format!(
                "give exactly one price for line {} ({})",
                l.line_no, l.sku
            )));
        };
        lines.push(NewLine {
            product_id: l.product_id,
            quantity: l.quantity,
            unit_price: p.unit_price,
            tax_rate: p.tax_rate,
            unit_id: None,
            extensions: p.extensions.clone(),
        });
    }
    if input.prices.len() != req.lines.len() {
        return Err(bad(
            "a price was given for a line that is not on this requisition",
        ));
    }
    let order = create(
        c,
        actor,
        PurchaseOrderInput {
            supplier_id: input.supplier_id,
            warehouse_id: req.header.warehouse_id,
            currency: input.currency,
            expected_date: input.expected_date.or(req.header.needed_by),
            notes: input
                .notes
                .or_else(|| Some(format!("From requisition {}", req.header.number))),
            extensions: input.extensions,
            lines,
        },
    )
    .await?;
    sqlx::query("UPDATE purchase_requisitions SET status = 'converted', purchase_order_id = $2, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(order.header.id)
        .execute(&mut *c)
        .await?;
    actor
        .record(
            c,
            "purchase_requisition.converted",
            "purchase_requisition",
            id,
            json!({ "purchase_order_id": order.header.id, "purchase_order": order.header.number }),
        )
        .await?;
    Ok(order)
}

/// Called when a purchase order is cancelled: a requisition converted into it returns to `approved` so the need is not lost.
pub(crate) async fn reopen_for_order(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    purchase_order_id: Uuid,
) -> Result<(), ApiError> {
    let reopened: Option<Uuid> = sqlx::query_scalar(
        "UPDATE purchase_requisitions SET status = 'approved', purchase_order_id = NULL, updated_at = now()
          WHERE purchase_order_id = $1 AND status = 'converted' RETURNING id",
    )
    .bind(purchase_order_id)
    .fetch_optional(&mut *c)
    .await?;
    if let Some(id) = reopened {
        actor
            .record(
                c,
                "purchase_requisition.reopened",
                "purchase_requisition",
                id,
                json!({ "purchase_order_id": purchase_order_id }),
            )
            .await?;
    }
    Ok(())
}
