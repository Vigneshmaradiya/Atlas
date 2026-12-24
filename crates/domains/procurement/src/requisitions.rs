//! Purchase requisitions: an internal request to buy, approved by someone else, then converted into a draft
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
    /// What it is expected to cost, in the policy currency (0 or more, at most 2 decimals). Needed to submit while a
    /// requisition approval policy is set; it decides how many approvals the requisition needs.
    #[serde(default, with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>, example = "1500.00")]
    pub estimated_amount: Option<Decimal>,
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
    #[serde(with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>)]
    pub estimated_amount: Option<Decimal>,
    /// 1 or 2, fixed when the requisition is submitted.
    pub approvals_required: i32,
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

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct RequisitionApproval {
    pub step_no: i32,
    pub approved_by: Uuid,
    pub approved_by_name: Option<String>,
    pub approved_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Requisition {
    #[serde(flatten)]
    pub header: RequisitionHeader,
    pub lines: Vec<RequisitionLine>,
    /// The approvals given so far, in order. `approvals_required` says how many are needed.
    pub approvals: Vec<RequisitionApproval>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RequisitionPolicy {
    /// None while no policy is set: one approval is always enough.
    pub currency: Option<String>,
    #[serde(with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>)]
    pub min_amount: Option<Decimal>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RequisitionPolicyInput {
    /// 3-letter code; the estimates are in this currency.
    pub currency: String,
    /// Requisitions estimated at or above this need two distinct approvers. Greater than 0, at most 2 decimals.
    /// Null restores the default (one approval).
    #[serde(with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>, example = "50000")]
    pub min_amount: Option<Decimal>,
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
    /// Values of the order's custom fields (ADR 0009); a required field must be given here.
    #[schema(value_type = Option<std::collections::HashMap<String, serde_json::Value>>)]
    pub extensions: Option<serde_json::Map<String, serde_json::Value>>,
    /// A price for every line.
    pub prices: Vec<PriceInput>,
}

fn check(input: &RequisitionInput) -> Result<(Option<String>, Vec<Option<String>>), ApiError> {
    if input
        .estimated_amount
        .is_some_and(|a| a.is_sign_negative() || a.scale() > 2)
    {
        return Err(bad(
            "the estimated amount must be 0 or more with at most 2 decimals",
        ));
    }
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
        "INSERT INTO purchase_requisitions (tenant_id, number, company_id, warehouse_id, needed_by, reason, created_by, estimated_amount)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7) RETURNING id",
    )
    .bind(&number)
    .bind(company)
    .bind(input.warehouse_id)
    .bind(input.needed_by)
    .bind(&reason)
    .bind(actor.user_id)
    .bind(input.estimated_amount)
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
                r.needed_by, r.reason, r.estimated_amount, r.approvals_required::int AS approvals_required, r.created_by, r.created_at, r.submitted_at, r.decided_by, r.decided_at, r.decision_reason,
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
    let approvals = sqlx::query_as(
        "SELECT a.step_no::int AS step_no, a.approved_by, COALESCE(u.display_name, u.email) AS approved_by_name, a.approved_at
           FROM purchase_requisition_approvals a
           JOIN users u ON u.tenant_id = a.tenant_id AND u.id = a.approved_by
          WHERE a.requisition_id = $1 ORDER BY a.step_no",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    Ok(Requisition {
        header,
        lines,
        approvals,
    })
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

/// Tells approvers (everyone with `requisition.approve` except the creator and anyone who already approved) that it
/// waits for them, or the creator how it went. Runs on the transaction of the status change.
async fn notify(
    c: &mut PgConnection,
    id: Uuid,
    kind: &str,
    title_tail: &str,
    body: &str,
) -> Result<(), ApiError> {
    let (creator, number): (Uuid, String) =
        sqlx::query_as("SELECT created_by, number FROM purchase_requisitions WHERE id = $1")
            .bind(id)
            .fetch_one(&mut *c)
            .await?;
    let title = format!("Requisition {number} {title_tail}");
    let note = atlas_notifications::Note {
        kind,
        title: &title,
        body,
        link: &format!("/requisitions/{id}"),
        source_type: "purchase_requisition",
        source_id: id,
        dedupe_key: None,
    };
    if kind == "approval_requested" {
        let mut skip: Vec<Uuid> = sqlx::query_scalar(
            "SELECT approved_by FROM purchase_requisition_approvals WHERE requisition_id = $1",
        )
        .bind(id)
        .fetch_all(&mut *c)
        .await?;
        skip.push(creator);
        atlas_notifications::notify_holders(c, "requisition.approve", None, &skip, &note).await?;
    } else {
        atlas_notifications::notify(c, creator, &note).await?;
    }
    Ok(())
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
    sqlx::query("UPDATE purchase_requisitions SET company_id = $2, warehouse_id = $3, needed_by = $4, reason = $5, estimated_amount = $6, updated_at = now() WHERE id = $1")
        .bind(id)
        .bind(company)
        .bind(input.warehouse_id)
        .bind(input.needed_by)
        .bind(&reason)
        .bind(input.estimated_amount)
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
    // The policy is read now and the result stored, so a later policy change leaves this requisition alone.
    let policy = get_policy(c).await?;
    let estimate: Option<Decimal> =
        sqlx::query_scalar("SELECT estimated_amount FROM purchase_requisitions WHERE id = $1")
            .bind(id)
            .fetch_one(&mut *c)
            .await?;
    let required: i16 = match (policy.min_amount, estimate) {
        (None, _) => 1,
        (Some(_), None) => {
            return Err(bad(
                "give an estimated amount: the approval policy uses it to decide how many approvals are needed",
            ))
        }
        (Some(min), Some(est)) if est >= min => 2,
        _ => 1,
    };
    sqlx::query("UPDATE purchase_requisitions SET approvals_required = $2 WHERE id = $1")
        .bind(id)
        .bind(required)
        .execute(&mut *c)
        .await?;
    let r = move_to(c, actor, id, "UPDATE purchase_requisitions SET status = 'submitted', submitted_at = now(), updated_at = now() WHERE id = $1 AND $2 = created_by", "purchase_requisition.submitted", json!({ "approvals_required": required })).await?;
    notify(c, id, "approval_requested", "needs your decision", "").await?;
    Ok(r)
}

/// The tenant's requisition approval policy (no threshold while none is set).
pub async fn get_policy(c: &mut PgConnection) -> Result<RequisitionPolicy, ApiError> {
    let row: Option<(String, Decimal)> =
        sqlx::query_as("SELECT currency, min_amount FROM requisition_approval_policies")
            .fetch_optional(&mut *c)
            .await?;
    Ok(RequisitionPolicy {
        currency: row.as_ref().map(|r| r.0.clone()),
        min_amount: row.map(|r| r.1),
    })
}

/// Sets the threshold from which a requisition needs two approvers; a null amount restores the default.
pub async fn put_policy(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: RequisitionPolicyInput,
) -> Result<RequisitionPolicy, ApiError> {
    match input.min_amount {
        None => {
            sqlx::query("DELETE FROM requisition_approval_policies")
                .execute(&mut *c)
                .await?;
        }
        Some(min) => {
            let currency = input.currency.trim().to_uppercase();
            if currency.len() != 3 || !currency.chars().all(|ch| ch.is_ascii_uppercase()) {
                return Err(bad("currency must be a three-letter code such as INR"));
            }
            if min <= Decimal::ZERO || min.scale() > 2 {
                return Err(bad(
                    "the threshold must be greater than 0 with at most 2 decimals",
                ));
            }
            sqlx::query(
                "INSERT INTO requisition_approval_policies (tenant_id, currency, min_amount)
                 VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2)
                 ON CONFLICT (tenant_id) DO UPDATE SET currency = EXCLUDED.currency, min_amount = EXCLUDED.min_amount, updated_at = now()",
            )
            .bind(&currency)
            .bind(min)
            .execute(&mut *c)
            .await?;
        }
    }
    let view = get_policy(c).await?;
    actor
        .record(
            c,
            "requisition_approval_policy.updated",
            "requisition_approval_policy",
            Uuid::nil(),
            json!({ "currency": view.currency, "min_amount": view.min_amount.map(|m| m.to_string()) }),
        )
        .await?;
    Ok(view)
}

/// Gives one approval. With one required it moves submitted -> approved; with two, the first leaves it submitted and the
/// second (a different person) approves it. The creator cannot approve their own (segregation of duties). The caller has
/// already checked `requisition.approve`.
/// The requisition as the workflow engine sees it (ADR 0019). Its estimate has no currency of its own.
pub async fn workflow_doc(
    c: &mut PgConnection,
    id: Uuid,
) -> Result<atlas_workflow::Doc<'static>, ApiError> {
    let (creator, amount, company, warehouse, open, settled): (Uuid, Option<Decimal>, Uuid, Uuid, bool, bool) = sqlx::query_as(
        "SELECT created_by, estimated_amount, company_id, warehouse_id, status = 'submitted', status NOT IN ('draft', 'submitted') FROM purchase_requisitions WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or(ApiError::NotFound("purchase requisition"))?;
    Ok(atlas_workflow::Doc {
        doc_type: "requisition",
        id,
        creator,
        open,
        settled,
        ctx: atlas_workflow::Ctx {
            amount,
            currency: None,
            company_id: Some(company),
            warehouse_id: Some(warehouse),
        },
    })
}

pub async fn approve(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
) -> Result<Requisition, ApiError> {
    approve_with(c, actor, id, None).await
}

/// [`approve`] with a comment, which only an active workflow (ADR 0019) records. With one, the engine's steps replace
/// `approvals_required` and the approvals table for this requisition.
pub async fn approve_with(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    comment: Option<&str>,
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
    let doc = workflow_doc(c, id).await?;
    if atlas_workflow::governs(c, &doc).await? {
        return match atlas_workflow::decide(c, actor, &doc, true, comment).await? {
            atlas_workflow::Outcome::Approved => {
                move_to(c, actor, id, "UPDATE purchase_requisitions SET status = 'approved', decided_by = $2, decided_at = now(), updated_at = now() WHERE id = $1", "purchase_requisition.approved", json!({ "workflow": true })).await
            }
            _ => {
                actor
                    .record(c, "purchase_requisition.approval_given", "purchase_requisition", id, json!({ "workflow": true }))
                    .await?;
                get(c, id).await
            }
        };
    }
    let required: i16 =
        sqlx::query_scalar("SELECT approvals_required FROM purchase_requisitions WHERE id = $1")
            .bind(id)
            .fetch_one(&mut *c)
            .await?;
    let given: Vec<Uuid> = sqlx::query_scalar(
        "SELECT approved_by FROM purchase_requisition_approvals WHERE requisition_id = $1",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    if given.contains(&actor.user_id) {
        return Err(ApiError::Conflict(
            "you already gave an approval; a different person must give the next one".into(),
        ));
    }
    let step = given.len() as i16 + 1;
    sqlx::query(
        "INSERT INTO purchase_requisition_approvals (tenant_id, requisition_id, step_no, approved_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3)",
    )
    .bind(id)
    .bind(step)
    .bind(actor.user_id)
    .execute(&mut *c)
    .await?;
    if step < required {
        actor
            .record(
                c,
                "purchase_requisition.approval_given",
                "purchase_requisition",
                id,
                json!({ "step": step, "of": required }),
            )
            .await?;
        notify(c, id, "approval_requested", "needs a second approval", "").await?;
        return get(c, id).await;
    }
    let r = move_to(c, actor, id, "UPDATE purchase_requisitions SET status = 'approved', decided_by = $2, decided_at = now(), updated_at = now() WHERE id = $1", "purchase_requisition.approved", json!({ "step": step, "of": required })).await?;
    notify(c, id, "document_approved", "was approved", "").await?;
    Ok(r)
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
    let doc = workflow_doc(c, id).await?;
    if atlas_workflow::governs(c, &doc).await? {
        // The engine checks that the caller may decide the current step, and records the rejection in its history.
        atlas_workflow::decide(c, actor, &doc, false, Some(&reason)).await?;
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
    notify(c, id, "document_rejected", "was rejected", &reason).await?;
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
            tax_code_id: None,
            tax_group_id: None,
            unit_id: None,
            extensions: p.extensions.clone(),
        });
    }
    if input.prices.len() != req.lines.len() {
        return Err(bad(
            "a price was given for a line that is not on this requisition",
        ));
    }
    // The requisition's "needed by" is only a default: once it has passed it is not a date to expect a delivery on.
    let today: NaiveDate = sqlx::query_scalar("SELECT current_date")
        .fetch_one(&mut *c)
        .await?;
    let expected_date = input
        .expected_date
        .or(req.header.needed_by.filter(|d| *d >= today));
    let order = create(
        c,
        actor,
        PurchaseOrderInput {
            supplier_id: input.supplier_id,
            warehouse_id: req.header.warehouse_id,
            currency: input.currency,
            exchange_rate: None,
            expected_date,
            order_date: None,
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
