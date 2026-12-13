//! Supplier side: purchase orders received from customer organisations ("Incoming orders"), the supplier's answers (confirm,
//! reject, ship notice, invoice), and the buyer's draft supplier invoice made from an invoice message.
use crate::messages::{
    insert_message, ConfirmLine, ConfirmationPayload, InvoiceLine, InvoicePayload, Outgoing,
    PartnerSent, PurchaseOrderPayload, ShipLine, ShipNoticePayload,
};
use crate::{bad, TENANT};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

fn r2(d: Decimal) -> Decimal {
    d.round_dp_with_strategy(2, rust_decimal::RoundingStrategy::MidpointAwayFromZero)
}

/// Stores a received purchase order as an Incoming order (status `received`). Everything in the payload is validated first.
pub(crate) async fn receive(
    c: &mut PgConnection,
    p: &PurchaseOrderPayload,
    message_id: Uuid,
    link_key: Uuid,
    customer: Uuid,
) -> Result<Uuid, ApiError> {
    if p.lines.is_empty() || p.lines.len() > 200 {
        return Err(bad("an order needs 1-200 lines"));
    }
    if p.currency.len() != 3 || !p.currency.chars().all(|c| c.is_ascii_uppercase()) {
        return Err(bad("the currency must be 3 capital letters"));
    }
    if p.po_number.chars().count() > 60
        || p.notes.as_deref().is_some_and(|n| n.chars().count() > 1000)
    {
        return Err(bad("the order header is too long"));
    }
    let limit = Decimal::from(1_000_000_000_000_i64);
    let mut seen = std::collections::HashSet::new();
    for l in &p.lines {
        if l.line_no < 1
            || !seen.insert(l.line_no)
            || l.quantity <= Decimal::ZERO
            || l.quantity >= limit
            || l.unit_price < Decimal::ZERO
            || l.unit_price >= limit
            || l.quantity.scale() > 4
            || l.unit_price.scale() > 4
            || l.sku.chars().count() > 60
            || l.description.chars().count() > 200
            || l.unit.chars().count() > 20
        {
            return Err(bad(format!("order line {} is not valid", l.line_no)));
        }
    }
    let id: Uuid = sqlx::query_scalar(crate::sql(format!(
        "INSERT INTO incoming_orders (tenant_id, link_key, message_id, customer_id, buyer_po_id, buyer_po_number, currency, requested_date, notes)
         VALUES ({TENANT}, $1, $2, $3, $4, $5, $6, $7, $8) RETURNING id"
    )))
    .bind(link_key)
    .bind(message_id)
    .bind(customer)
    .bind(p.po_id)
    .bind(&p.po_number)
    .bind(&p.currency)
    .bind(p.requested_date)
    .bind(&p.notes)
    .fetch_one(&mut *c)
    .await?;
    for l in &p.lines {
        sqlx::query(crate::sql(format!(
            "INSERT INTO incoming_order_lines (tenant_id, incoming_order_id, line_no, sku, description, unit, quantity, unit_price)
             VALUES ({TENANT}, $1, $2, $3, $4, $5, $6, $7)"
        )))
        .bind(id)
        .bind(l.line_no)
        .bind(&l.sku)
        .bind(&l.description)
        .bind(&l.unit)
        .bind(l.quantity)
        .bind(l.unit_price)
        .execute(&mut *c)
        .await?;
    }
    Ok(id)
}

/// A draft supplier invoice in the buyer's books, matched to its purchase order. It is attributed to the order's creator (the
/// invoice needs an owner) and is posted by nobody: the buyer's normal three-way match and posting still apply.
pub(crate) async fn draft_invoice(
    c: &mut PgConnection,
    po_id: Uuid,
    creator: Uuid,
    p: &InvoicePayload,
) -> Result<Uuid, ApiError> {
    use atlas_finance::ap::{
        InvoiceInput as FinanceInvoiceInput, InvoiceLineInput, PoFact, PoFacts,
    };
    let po = atlas_procurement::get(c, po_id).await?;
    let facts = PoFacts {
        purchase_order_id: po.header.id,
        company_id: po.header.company_id,
        supplier_id: po.header.supplier_id,
        currency: po.header.currency.clone(),
        status: po.header.status.clone(),
        lines: po
            .lines
            .iter()
            .map(|l| PoFact {
                line_no: l.line_no,
                product_id: l.product_id,
                ordered: l.quantity,
                received: l.received_quantity / l.uom_factor,
                unit_price: l.unit_price,
                tax_rate: l.tax_rate,
                tax_code_id: l.tax_code_id,
                tax_group_id: l.tax_group_id,
            })
            .collect(),
    };
    let input = FinanceInvoiceInput {
        purchase_order_id: po_id,
        supplier_invoice_number: p.invoice_number.clone(),
        invoice_date: p.invoice_date,
        due_date: p.due_date,
        exchange_rate: None,
        lines: p
            .lines
            .iter()
            .map(|l| InvoiceLineInput {
                po_line_no: l.line_no,
                quantity: l.quantity,
                unit_price: l.unit_price,
                tax_code_id: None,
                tax_group_id: None,
            })
            .collect(),
    };
    let actor = Actor {
        user_id: creator,
        request_id: "partner-message",
    };
    let inv = atlas_finance::ap::create_invoice(c, &actor, input, &facts).await?;
    Ok(inv.header.id)
}

// ---- Reading

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct IncomingSummary {
    pub id: Uuid,
    pub customer_id: Uuid,
    pub customer_name: String,
    pub buyer_po_number: String,
    pub currency: String,
    pub requested_date: Option<NaiveDate>,
    /// received, confirmed or rejected.
    pub status: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub total: Decimal,
    pub shipped_at: Option<DateTime<Utc>>,
    pub invoiced_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct IncomingLine {
    pub line_no: i32,
    pub sku: String,
    pub description: String,
    pub unit: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub quantity: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub unit_price: Decimal,
    #[serde(with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>)]
    pub confirmed_quantity: Option<Decimal>,
    pub confirmed_date: Option<NaiveDate>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct IncomingOrder {
    #[serde(flatten)]
    pub summary: IncomingSummary,
    pub notes: Option<String>,
    pub reject_reason: Option<String>,
    pub lines: Vec<IncomingLine>,
}

const SUMMARY: &str = "SELECT o.id, o.customer_id, cu.name AS customer_name, o.buyer_po_number, o.currency, o.requested_date, o.status,
       COALESCE((SELECT sum(round(l.quantity * l.unit_price, 2)) FROM incoming_order_lines l WHERE l.incoming_order_id = o.id), 0) AS total,
       o.shipped_at, o.invoiced_at, o.created_at
  FROM incoming_orders o JOIN customers cu ON cu.tenant_id = o.tenant_id AND cu.id = o.customer_id";

pub async fn list(
    c: &mut PgConnection,
    status: Option<&str>,
) -> Result<Vec<IncomingSummary>, ApiError> {
    Ok(sqlx::query_as(crate::sql(format!("{SUMMARY} WHERE ($1::text IS NULL OR o.status = $1) ORDER BY o.created_at DESC, o.id LIMIT 200")))
        .bind(status)
        .fetch_all(c)
        .await?)
}

pub async fn get(c: &mut PgConnection, id: Uuid) -> Result<IncomingOrder, ApiError> {
    let summary: IncomingSummary = sqlx::query_as(crate::sql(format!("{SUMMARY} WHERE o.id = $1")))
        .bind(id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(ApiError::NotFound("incoming order"))?;
    let (notes, reject_reason): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT notes, reject_reason FROM incoming_orders WHERE id = $1")
            .bind(id)
            .fetch_one(&mut *c)
            .await?;
    let lines = sqlx::query_as(
        "SELECT line_no, sku, description, unit, quantity, unit_price, confirmed_quantity, confirmed_date
         FROM incoming_order_lines WHERE incoming_order_id = $1 ORDER BY line_no",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    Ok(IncomingOrder {
        summary,
        notes,
        reject_reason,
        lines,
    })
}

// ---- The supplier's answers

#[derive(Debug, Deserialize, ToSchema)]
pub struct ConfirmLineInput {
    pub line_no: i32,
    /// 0 to the ordered quantity.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub quantity: Decimal,
    pub date: Option<NaiveDate>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct IncomingConfirmInput {
    /// One entry per order line.
    pub lines: Vec<ConfirmLineInput>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct IncomingRejectInput {
    /// 1-500 characters.
    pub reason: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ShipLineInput {
    pub line_no: i32,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub quantity: Decimal,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct IncomingShipInput {
    pub ship_date: NaiveDate,
    pub expected_arrival: Option<NaiveDate>,
    /// A carrier or tracking reference, up to 100 characters.
    pub reference: Option<String>,
    /// Leave empty to ship everything confirmed.
    #[serde(default)]
    pub lines: Vec<ShipLineInput>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct IncomingInvoiceInput {
    /// Your own invoice number, 1-50 characters.
    pub invoice_number: String,
    pub invoice_date: NaiveDate,
    pub due_date: NaiveDate,
}

struct Head {
    link_key: Uuid,
    status: String,
    buyer_po_id: Uuid,
    buyer_po_number: String,
    shipped: bool,
    invoiced: bool,
}

async fn head(c: &mut PgConnection, id: Uuid) -> Result<Head, ApiError> {
    let r: (Uuid, String, Uuid, String, bool, bool) = sqlx::query_as(
        "SELECT link_key, status, buyer_po_id, buyer_po_number, shipped_at IS NOT NULL, invoiced_at IS NOT NULL
         FROM incoming_orders WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or(ApiError::NotFound("incoming order"))?;
    Ok(Head {
        link_key: r.0,
        status: r.1,
        buyer_po_id: r.2,
        buyer_po_number: r.3,
        shipped: r.4,
        invoiced: r.5,
    })
}

async fn answer(
    c: &mut PgConnection,
    h: &Head,
    id: Uuid,
    kind: &str,
    dedupe: &str,
    payload: serde_json::Value,
) -> Result<PartnerSent, ApiError> {
    insert_message(
        c,
        Outgoing {
            link_key: h.link_key,
            kind,
            doc_id: id,
            doc_number: &h.buyer_po_number,
            dedupe: format!("incoming:{id}:{dedupe}"),
            payload,
        },
    )
    .await
}

fn json<T: Serialize>(v: &T) -> Result<serde_json::Value, ApiError> {
    serde_json::to_value(v).map_err(ApiError::internal)
}

pub async fn confirm(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    input: IncomingConfirmInput,
) -> Result<PartnerSent, ApiError> {
    let h = head(c, id).await?;
    if h.status != "received" {
        return Err(ApiError::Conflict(
            "This order has already been answered.".into(),
        ));
    }
    let ordered: Vec<(i32, Decimal)> = sqlx::query_as("SELECT line_no, quantity FROM incoming_order_lines WHERE incoming_order_id = $1 ORDER BY line_no")
        .bind(id)
        .fetch_all(&mut *c)
        .await?;
    if input.lines.len() != ordered.len() {
        return Err(bad("answer every line of the order"));
    }
    let mut any = false;
    let mut lines = Vec::new();
    for (line_no, qty) in &ordered {
        let l = input
            .lines
            .iter()
            .find(|l| l.line_no == *line_no)
            .ok_or_else(|| bad(format!("line {line_no} is missing")))?;
        if l.quantity < Decimal::ZERO || l.quantity > *qty || l.quantity.scale() > 4 {
            return Err(bad(format!("line {line_no}: confirm between 0 and {qty}")));
        }
        any |= l.quantity > Decimal::ZERO;
        lines.push(ConfirmLine {
            line_no: *line_no,
            quantity: l.quantity,
            date: l.date,
        });
    }
    if !any {
        return Err(bad("confirm at least one line, or reject the order"));
    }
    for l in &lines {
        sqlx::query("UPDATE incoming_order_lines SET confirmed_quantity = $2, confirmed_date = $3 WHERE incoming_order_id = $1 AND line_no = $4")
            .bind(id)
            .bind(l.quantity)
            .bind(l.date)
            .bind(l.line_no)
            .execute(&mut *c)
            .await?;
    }
    sqlx::query("UPDATE incoming_orders SET status = 'confirmed', decided_by = $2, decided_at = now() WHERE id = $1")
        .bind(id)
        .bind(actor.user_id)
        .execute(&mut *c)
        .await?;
    let p = ConfirmationPayload {
        po_id: h.buyer_po_id,
        po_number: h.buyer_po_number.clone(),
        accepted: true,
        reason: None,
        lines,
    };
    let sent = answer(
        c,
        &h,
        id,
        "order_confirmation",
        "order_confirmation",
        json(&p)?,
    )
    .await?;
    actor
        .record(
            c,
            "incoming_order.confirmed",
            "incoming_order",
            id,
            serde_json::json!({ "message_id": sent.message_id }),
        )
        .await?;
    Ok(sent)
}

pub async fn reject(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    input: IncomingRejectInput,
) -> Result<PartnerSent, ApiError> {
    let reason = input.reason.trim().to_string();
    if reason.is_empty() || reason.chars().count() > 500 {
        return Err(bad("give a reason of 1-500 characters"));
    }
    let h = head(c, id).await?;
    if h.status != "received" {
        return Err(ApiError::Conflict(
            "This order has already been answered.".into(),
        ));
    }
    sqlx::query("UPDATE incoming_orders SET status = 'rejected', reject_reason = $2, decided_by = $3, decided_at = now() WHERE id = $1")
        .bind(id)
        .bind(&reason)
        .bind(actor.user_id)
        .execute(&mut *c)
        .await?;
    let p = ConfirmationPayload {
        po_id: h.buyer_po_id,
        po_number: h.buyer_po_number.clone(),
        accepted: false,
        reason: Some(reason),
        lines: vec![],
    };
    let sent = answer(
        c,
        &h,
        id,
        "order_confirmation",
        "order_confirmation",
        json(&p)?,
    )
    .await?;
    actor
        .record(
            c,
            "incoming_order.rejected",
            "incoming_order",
            id,
            serde_json::json!({ "message_id": sent.message_id }),
        )
        .await?;
    Ok(sent)
}

/// Tells the buyer what ships and when. One ship notice per order in this slice. Nothing is posted anywhere.
pub async fn ship(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    input: IncomingShipInput,
) -> Result<PartnerSent, ApiError> {
    let h = head(c, id).await?;
    if h.status != "confirmed" {
        return Err(ApiError::Conflict(
            "Only a confirmed order can be shipped.".into(),
        ));
    }
    if h.shipped {
        return Err(ApiError::Conflict(
            "A ship notice was already sent for this order.".into(),
        ));
    }
    if input
        .reference
        .as_deref()
        .is_some_and(|r| r.chars().count() > 100)
    {
        return Err(bad("the reference is too long"));
    }
    if input.expected_arrival.is_some_and(|d| d < input.ship_date) {
        return Err(bad("the expected arrival must not be before the ship date"));
    }
    let confirmed: Vec<(i32, Decimal)> = sqlx::query_as(
        "SELECT line_no, confirmed_quantity FROM incoming_order_lines WHERE incoming_order_id = $1 AND confirmed_quantity > 0 ORDER BY line_no",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    let lines: Vec<ShipLine> = if input.lines.is_empty() {
        confirmed
            .iter()
            .map(|(n, q)| ShipLine {
                line_no: *n,
                quantity: *q,
            })
            .collect()
    } else {
        let mut out = Vec::new();
        for l in &input.lines {
            let max = confirmed
                .iter()
                .find(|(n, _)| *n == l.line_no)
                .map(|(_, q)| *q)
                .ok_or_else(|| bad(format!("line {} was not confirmed", l.line_no)))?;
            if l.quantity <= Decimal::ZERO
                || l.quantity > max
                || l.quantity.scale() > 4
                || out.iter().any(|o: &ShipLine| o.line_no == l.line_no)
            {
                return Err(bad(format!(
                    "line {}: ship more than 0 and at most {max}, once",
                    l.line_no
                )));
            }
            out.push(ShipLine {
                line_no: l.line_no,
                quantity: l.quantity,
            });
        }
        out
    };
    let p = ShipNoticePayload {
        po_id: h.buyer_po_id,
        po_number: h.buyer_po_number.clone(),
        ship_date: input.ship_date,
        expected_arrival: input.expected_arrival,
        reference: input
            .reference
            .map(|r| r.trim().to_string())
            .filter(|r| !r.is_empty()),
        lines,
    };
    let sent = answer(c, &h, id, "ship_notice", "ship_notice", json(&p)?).await?;
    sqlx::query("UPDATE incoming_orders SET shipped_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *c)
        .await?;
    actor
        .record(
            c,
            "incoming_order.shipped",
            "incoming_order",
            id,
            serde_json::json!({ "message_id": sent.message_id }),
        )
        .await?;
    Ok(sent)
}

/// Sends the invoice for what was confirmed, at the ordered prices. The buyer gets a DRAFT supplier invoice, not a posting.
pub async fn invoice(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    input: IncomingInvoiceInput,
) -> Result<PartnerSent, ApiError> {
    let h = head(c, id).await?;
    if h.status != "confirmed" {
        return Err(ApiError::Conflict(
            "Only a confirmed order can be invoiced.".into(),
        ));
    }
    if h.invoiced {
        return Err(ApiError::Conflict(
            "An invoice was already sent for this order.".into(),
        ));
    }
    let number = input.invoice_number.trim().to_string();
    if number.is_empty() || number.chars().count() > 50 {
        return Err(bad("the invoice number must be 1-50 characters"));
    }
    if input.due_date < input.invoice_date {
        return Err(bad("the due date must not be before the invoice date"));
    }
    let rows: Vec<(i32, Decimal, Decimal)> = sqlx::query_as(
        "SELECT line_no, confirmed_quantity, unit_price FROM incoming_order_lines WHERE incoming_order_id = $1 AND confirmed_quantity > 0 ORDER BY line_no",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    if rows.is_empty() || rows.iter().map(|(_, q, p)| r2(q * p)).sum::<Decimal>() <= Decimal::ZERO {
        return Err(bad("there is nothing to invoice"));
    }
    let p = InvoicePayload {
        po_id: h.buyer_po_id,
        po_number: h.buyer_po_number.clone(),
        invoice_number: number,
        invoice_date: input.invoice_date,
        due_date: input.due_date,
        lines: rows
            .into_iter()
            .map(|(line_no, quantity, unit_price)| InvoiceLine {
                line_no,
                quantity,
                unit_price,
            })
            .collect(),
    };
    let sent = answer(c, &h, id, "invoice", "invoice", json(&p)?).await?;
    sqlx::query("UPDATE incoming_orders SET invoiced_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *c)
        .await?;
    actor
        .record(
            c,
            "incoming_order.invoiced",
            "incoming_order",
            id,
            serde_json::json!({ "message_id": sent.message_id }),
        )
        .await?;
    Ok(sent)
}
