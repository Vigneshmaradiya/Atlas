//! The exchange (ADR 0052): the sender writes one append-only row in `partner_messages`; the recipient later reads it under its
//! own tenant, re-checks everything, and creates a local record (never an automatic posting).
use crate::{active_by_key, bad, TENANT};
use atlas_audit::{Actor, ActorKind, Entry};
use atlas_errors::ApiError;
use atlas_notifications::Note;
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, PgPool};
use utoipa::ToSchema;
use uuid::Uuid;

/// Payload schema version this build writes and reads.
pub const VERSION: i32 = 1;

#[derive(Debug, Serialize, Deserialize)]
pub struct PoLine {
    pub line_no: i32,
    pub sku: String,
    pub description: String,
    pub unit: String,
    #[serde(with = "rust_decimal::serde::str")]
    pub quantity: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub unit_price: Decimal,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PurchaseOrderPayload {
    pub po_id: Uuid,
    pub po_number: String,
    pub currency: String,
    pub order_date: NaiveDate,
    pub requested_date: Option<NaiveDate>,
    pub notes: Option<String>,
    pub lines: Vec<PoLine>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ConfirmLine {
    pub line_no: i32,
    #[serde(with = "rust_decimal::serde::str")]
    pub quantity: Decimal,
    pub date: Option<NaiveDate>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ConfirmationPayload {
    pub po_id: Uuid,
    pub po_number: String,
    pub accepted: bool,
    pub reason: Option<String>,
    pub lines: Vec<ConfirmLine>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ShipLine {
    pub line_no: i32,
    #[serde(with = "rust_decimal::serde::str")]
    pub quantity: Decimal,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ShipNoticePayload {
    pub po_id: Uuid,
    pub po_number: String,
    pub ship_date: NaiveDate,
    pub expected_arrival: Option<NaiveDate>,
    pub reference: Option<String>,
    pub lines: Vec<ShipLine>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct InvoiceLine {
    pub line_no: i32,
    #[serde(with = "rust_decimal::serde::str")]
    pub quantity: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    pub unit_price: Decimal,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct InvoicePayload {
    pub po_id: Uuid,
    pub po_number: String,
    pub invoice_number: String,
    pub invoice_date: NaiveDate,
    pub due_date: NaiveDate,
    pub lines: Vec<InvoiceLine>,
}

/// What was sent. `recipient` is the organisation whose inbox should now be processed (after this transaction commits).
#[derive(Debug, Serialize, ToSchema)]
pub struct PartnerSent {
    pub message_id: Uuid,
    #[serde(skip)]
    pub recipient: Uuid,
    /// True when this exact document had been sent before (nothing new was written).
    pub already_sent: bool,
}

pub(crate) struct Outgoing<'a> {
    pub link_key: Uuid,
    pub kind: &'a str,
    pub doc_id: Uuid,
    pub doc_number: &'a str,
    pub dedupe: String,
    pub payload: serde_json::Value,
}

/// Writes the message as the sender. The database refuses a sender that is not this organisation, a recipient that is not the
/// other end of this organisation's own active link, and a document kind that does not suit this side of the trade.
pub(crate) async fn insert_message(
    c: &mut PgConnection,
    o: Outgoing<'_>,
) -> Result<PartnerSent, ApiError> {
    let recipient = active_by_key(c, o.link_key).await?.ok_or_else(|| {
        ApiError::Conflict("There is no active connection with this organisation.".into())
    })?;
    let fresh: Option<Uuid> = sqlx::query_scalar(crate::sql(format!(
        "INSERT INTO partner_messages (link_key, sender_tenant_id, recipient_tenant_id, kind, schema_version, payload,
                                       sender_doc_id, sender_doc_number, dedupe_key)
         VALUES ($1, {TENANT}, $2, $3, {VERSION}, $4, $5, $6, $7)
         ON CONFLICT (sender_tenant_id, dedupe_key) DO NOTHING RETURNING id"
    )))
    .bind(o.link_key)
    .bind(recipient)
    .bind(o.kind)
    .bind(&o.payload)
    .bind(o.doc_id)
    .bind(o.doc_number)
    .bind(&o.dedupe)
    .fetch_optional(&mut *c)
    .await?;
    match fresh {
        Some(id) => Ok(PartnerSent {
            message_id: id,
            recipient,
            already_sent: false,
        }),
        None => {
            let id: Uuid = sqlx::query_scalar(crate::sql(format!("SELECT id FROM partner_messages WHERE dedupe_key = $1 AND sender_tenant_id = {TENANT}")))
                .bind(&o.dedupe)
                .fetch_one(&mut *c)
                .await?;
            Ok(PartnerSent {
                message_id: id,
                recipient,
                already_sent: true,
            })
        }
    }
}

/// Sends an approved purchase order to its supplier, which must be connected. Sending twice returns the first message.
pub async fn send_purchase_order(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    po_id: Uuid,
) -> Result<PartnerSent, ApiError> {
    let po = atlas_procurement::get(c, po_id).await?;
    if po.header.status != "approved" {
        return Err(ApiError::Conflict(
            "Only an approved purchase order can be sent to the supplier.".into(),
        ));
    }
    let link_key: Option<Uuid> = sqlx::query_scalar(
        "SELECT link_key FROM partner_links WHERE supplier_id = $1 AND status = 'active'",
    )
    .bind(po.header.supplier_id)
    .fetch_optional(&mut *c)
    .await?;
    let link_key = link_key.ok_or_else(|| {
        ApiError::Conflict("This supplier is not connected on Atlas. Invite them first.".into())
    })?;
    let payload = PurchaseOrderPayload {
        po_id,
        po_number: po.header.number.clone(),
        currency: po.header.currency.clone(),
        order_date: po.header.order_date,
        requested_date: po.header.expected_date,
        notes: po.header.notes.clone(),
        lines: po
            .lines
            .iter()
            .map(|l| PoLine {
                line_no: l.line_no,
                sku: l.sku.clone(),
                description: l.product_name.clone(),
                unit: l.unit_code.clone(),
                quantity: l.quantity,
                unit_price: l.unit_price,
            })
            .collect(),
    };
    let sent = insert_message(
        c,
        Outgoing {
            link_key,
            kind: "purchase_order",
            doc_id: po_id,
            doc_number: &po.header.number,
            dedupe: format!("po:{po_id}:purchase_order:{VERSION}"),
            payload: serde_json::to_value(&payload).map_err(ApiError::internal)?,
        },
    )
    .await?;
    if !sent.already_sent {
        sqlx::query(crate::sql(format!(
            "INSERT INTO purchase_order_partner_events (tenant_id, purchase_order_id, kind, message_id)
             VALUES ({TENANT}, $1, 'sent', $2)"
        )))
        .bind(po_id)
        .bind(sent.message_id)
        .execute(&mut *c)
        .await?;
        actor
            .record(
                c,
                "purchase_order.sent_to_partner",
                "purchase_order",
                po_id,
                serde_json::json!({ "message_id": sent.message_id }),
            )
            .await?;
    }
    Ok(sent)
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct PoEvent {
    /// sent, confirmed, rejected, shipped or invoiced.
    pub kind: String,
    pub occurred_at: DateTime<Utc>,
    /// What the supplier said (lines, dates, reason, invoice number...).
    #[schema(value_type = Object)]
    pub detail: serde_json::Value,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PoPartner {
    /// The supplier's connection (active link), if any.
    pub connected: bool,
    pub counterparty_name: Option<String>,
    pub sent: bool,
    /// Newest status: sent, confirmed, rejected, shipped or invoiced (none when never sent).
    pub status: Option<String>,
    pub events: Vec<PoEvent>,
}

/// The partner status of one purchase order: whether its supplier is connected and what the supplier has told us.
pub async fn po_partner(c: &mut PgConnection, po_id: Uuid) -> Result<PoPartner, ApiError> {
    let events: Vec<PoEvent> = sqlx::query_as(
        "SELECT kind, occurred_at, detail FROM purchase_order_partner_events WHERE purchase_order_id = $1 ORDER BY occurred_at, id",
    )
    .bind(po_id)
    .fetch_all(&mut *c)
    .await?;
    let link: Option<Option<String>> = sqlx::query_scalar(
        "SELECT l.counterparty_name FROM partner_links l JOIN purchase_orders po ON po.tenant_id = l.tenant_id AND po.supplier_id = l.supplier_id
         WHERE po.id = $1 AND l.status = 'active'",
    )
    .bind(po_id)
    .fetch_optional(&mut *c)
    .await?;
    Ok(PoPartner {
        connected: link.is_some(),
        counterparty_name: link.flatten(),
        sent: events.iter().any(|e| e.kind == "sent"),
        status: events.last().map(|e| e.kind.clone()),
        events,
    })
}

// ---- Recipient side

#[derive(sqlx::FromRow)]
struct Message {
    id: Uuid,
    link_key: Uuid,
    sender_tenant_id: Uuid,
    kind: String,
    schema_version: i32,
    payload: serde_json::Value,
    sender_doc_id: Uuid,
    sender_doc_number: Option<String>,
}

/// Processes every message waiting for `tenant`, each in its own transaction under that tenant (never the sender's). A message
/// that cannot be applied (no active link, unknown order, bad payload) is recorded in the inbox as rejected, so it is not retried
/// forever; an unexpected failure leaves it for the next attempt. Safe to call at any time and from many places: a message is
/// consumed once (`partner_inbox` is unique per message). Returns how many were handled.
pub async fn process_inbox(pool: &PgPool, tenant: Uuid) -> Result<usize, ApiError> {
    let mut handled = 0;
    for _ in 0..10 {
        let mut tx = atlas_database::begin_tenant(pool, tenant).await?;
        let ids: Vec<Uuid> = sqlx::query_scalar(crate::sql(format!(
            "SELECT m.id FROM partner_messages m
             WHERE m.recipient_tenant_id = {TENANT} AND NOT EXISTS (SELECT 1 FROM partner_inbox i WHERE i.message_id = m.id)
             ORDER BY m.created_at, m.id LIMIT 25"
        )))
        .fetch_all(&mut *tx)
        .await?;
        tx.commit().await?;
        if ids.is_empty() {
            break;
        }
        let before = handled;
        for id in ids {
            let mut tx = atlas_database::begin_tenant(pool, tenant).await?;
            match apply(&mut tx, id).await {
                Ok(()) => {
                    tx.commit().await?;
                    handled += 1;
                }
                // Another processor consumed it first.
                Err(ApiError::Conflict(m)) if m == "already processed" => {}
                Err(
                    e @ (ApiError::Validation(_) | ApiError::Conflict(_) | ApiError::NotFound(_)),
                ) => {
                    drop(tx);
                    let mut tx = atlas_database::begin_tenant(pool, tenant).await?;
                    reject(&mut tx, id, &e.to_string()).await?;
                    tx.commit().await?;
                    handled += 1;
                }
                Err(e) => {
                    tracing::error!(error = %e, message = %id, "could not process partner message")
                }
            }
        }
        if handled == before {
            break;
        }
    }
    Ok(handled)
}

async fn reject(c: &mut PgConnection, id: Uuid, why: &str) -> Result<(), ApiError> {
    let note: String = why.chars().take(500).collect();
    sqlx::query(crate::sql(format!(
        "INSERT INTO partner_inbox (tenant_id, message_id, status, note) VALUES ({TENANT}, $1, 'rejected', $2)
         ON CONFLICT (tenant_id, message_id) DO NOTHING"
    )))
    .bind(id)
    .bind(&note)
    .execute(&mut *c)
    .await?;
    atlas_audit::record_as(
        c,
        ActorKind::System,
        Entry {
            actor: None,
            action: "partner.message_rejected",
            entity_type: "partner_message",
            entity_id: Some(id),
            request_id: None,
            metadata: serde_json::json!({ "reason": note }),
        },
    )
    .await?;
    Ok(())
}

fn check_text(s: &str, max: usize, what: &str) -> Result<(), ApiError> {
    if s.chars().count() > max {
        return Err(bad(format!("{what} is too long")));
    }
    Ok(())
}

fn parse<T: serde::de::DeserializeOwned>(m: &Message) -> Result<T, ApiError> {
    if m.schema_version != VERSION {
        return Err(bad(format!(
            "unsupported message version {}",
            m.schema_version
        )));
    }
    serde_json::from_value(m.payload.clone())
        .map_err(|_| bad("the message is not in the expected format"))
}

async fn apply(c: &mut PgConnection, id: Uuid) -> Result<(), ApiError> {
    let m: Message = sqlx::query_as(
        "SELECT id, link_key, sender_tenant_id, kind, schema_version, payload, sender_doc_id, sender_doc_number
         FROM partner_messages WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or(ApiError::NotFound("message"))?;
    // Re-check the link from our own side: it must be active and its other end must be the sender.
    #[allow(clippy::type_complexity)] // one row, destructured on the next lines
    let link: Option<(String, Option<Uuid>, Option<Uuid>, Option<String>)> = sqlx::query_as(
        "SELECT local_kind, supplier_id, customer_id, counterparty_name FROM partner_links
         WHERE link_key = $1 AND counterparty_tenant_id = $2 AND status = 'active'",
    )
    .bind(m.link_key)
    .bind(m.sender_tenant_id)
    .fetch_optional(&mut *c)
    .await?;
    let (my_kind, supplier_id, customer_id, partner) = link.ok_or_else(|| {
        ApiError::Conflict("there is no active connection with the sender".into())
    })?;
    let partner = partner.unwrap_or_else(|| "A partner".into());
    let (local_kind, local_id) = match m.kind.as_str() {
        "purchase_order" => {
            if my_kind != "customer" {
                return Err(bad("a purchase order only arrives from a customer"));
            }
            let customer = customer_id.ok_or_else(|| bad("the connection has no customer"))?;
            let order = crate::incoming::receive(
                c,
                &m.payload_as::<PurchaseOrderPayload>()?,
                m.id,
                m.link_key,
                customer,
            )
            .await?;
            let body = format!(
                "{partner} sent purchase order {}.",
                m.sender_doc_number.as_deref().unwrap_or("")
            );
            notify(
                c,
                "partner.write",
                "New order from a customer",
                &body,
                &format!("/incoming-orders/{order}"),
                "incoming_order",
                order,
                m.id,
            )
            .await?;
            ("incoming_order", order)
        }
        "order_confirmation" | "ship_notice" | "invoice" => {
            if my_kind != "supplier" {
                return Err(bad("this document only arrives from a supplier"));
            }
            let supplier = supplier_id.ok_or_else(|| bad("the connection has no supplier"))?;
            let po_id = match m.kind.as_str() {
                "order_confirmation" => m.payload_as::<ConfirmationPayload>()?.po_id,
                "ship_notice" => m.payload_as::<ShipNoticePayload>()?.po_id,
                _ => m.payload_as::<InvoicePayload>()?.po_id,
            };
            // The order must be ours, for this supplier, and must really have been sent to them.
            let po: Option<(String, Uuid)> = sqlx::query_as(
                "SELECT po.number, po.created_by FROM purchase_orders po WHERE po.id = $1 AND po.supplier_id = $2
                 AND EXISTS (SELECT 1 FROM purchase_order_partner_events e WHERE e.purchase_order_id = po.id AND e.kind = 'sent')",
            )
            .bind(po_id)
            .bind(supplier)
            .fetch_optional(&mut *c)
            .await?;
            let (po_number, creator) = po.ok_or(ApiError::NotFound("purchase order"))?;
            let (event, detail, title, local, local_id) = match m.kind.as_str() {
                "order_confirmation" => {
                    let p: ConfirmationPayload = parse(&m)?;
                    check_text(p.reason.as_deref().unwrap_or(""), 500, "the reason")?;
                    let kind = if p.accepted { "confirmed" } else { "rejected" };
                    let title = if p.accepted {
                        "Supplier confirmed your order"
                    } else {
                        "Supplier rejected your order"
                    };
                    (
                        kind,
                        serde_json::to_value(&p).map_err(ApiError::internal)?,
                        title,
                        "purchase_order_event",
                        Uuid::nil(),
                    )
                }
                "ship_notice" => {
                    let p: ShipNoticePayload = parse(&m)?;
                    check_text(p.reference.as_deref().unwrap_or(""), 100, "the reference")?;
                    if p.lines.is_empty() || p.lines.len() > 200 {
                        return Err(bad("a ship notice needs 1-200 lines"));
                    }
                    (
                        "shipped",
                        serde_json::to_value(&p).map_err(ApiError::internal)?,
                        "Supplier shipped your order",
                        "purchase_order_event",
                        Uuid::nil(),
                    )
                }
                _ => {
                    let p: InvoicePayload = parse(&m)?;
                    let invoice = crate::incoming::draft_invoice(c, po_id, creator, &p).await?;
                    (
                        "invoiced",
                        serde_json::json!({ "invoice_id": invoice, "invoice_number": p.invoice_number, "invoice_date": p.invoice_date, "due_date": p.due_date }),
                        "Supplier sent an invoice (draft created)",
                        "supplier_invoice",
                        invoice,
                    )
                }
            };
            let event_id: Uuid = sqlx::query_scalar(crate::sql(format!(
                "INSERT INTO purchase_order_partner_events (tenant_id, purchase_order_id, kind, message_id, detail)
                 VALUES ({TENANT}, $1, $2, $3, $4) RETURNING id"
            )))
            .bind(po_id)
            .bind(event)
            .bind(m.id)
            .bind(&detail)
            .fetch_one(&mut *c)
            .await?;
            let body = format!("{partner}: purchase order {po_number}.");
            notify(
                c,
                "purchase_order.write",
                title,
                &body,
                &format!("/purchase-orders/{po_id}"),
                "purchase_order",
                po_id,
                m.id,
            )
            .await?;
            (
                local,
                if local_id.is_nil() {
                    event_id
                } else {
                    local_id
                },
            )
        }
        _ => return Err(bad("unknown message kind")),
    };
    let done = sqlx::query(crate::sql(format!(
        "INSERT INTO partner_inbox (tenant_id, message_id, status, local_kind, local_id) VALUES ({TENANT}, $1, 'processed', $2, $3)
         ON CONFLICT (tenant_id, message_id) DO NOTHING"
    )))
    .bind(m.id)
    .bind(local_kind)
    .bind(local_id)
    .execute(&mut *c)
    .await?;
    if done.rows_affected() == 0 {
        return Err(ApiError::Conflict("already processed".into()));
    }
    atlas_audit::record_as(
        c,
        ActorKind::System,
        Entry {
            actor: None,
            action: "partner.message_received",
            entity_type: "partner_message",
            entity_id: Some(m.id),
            request_id: None,
            metadata: serde_json::json!({ "kind": m.kind, "from": partner, "document": m.sender_doc_number, "local_id": local_id, "doc_ref": m.sender_doc_id }),
        },
    )
    .await?;
    Ok(())
}

impl Message {
    fn payload_as<T: serde::de::DeserializeOwned>(&self) -> Result<T, ApiError> {
        parse(self)
    }
}

#[allow(clippy::too_many_arguments)]
async fn notify(
    c: &mut PgConnection,
    permission: &str,
    title: &str,
    body: &str,
    link: &str,
    source_type: &str,
    source_id: Uuid,
    message: Uuid,
) -> Result<(), ApiError> {
    let key = format!("partner:{message}");
    atlas_notifications::notify_holders(
        c,
        permission,
        None,
        &[],
        &Note {
            kind: "partner_event",
            title,
            body,
            link,
            source_type,
            source_id,
            dedupe_key: Some(&key),
        },
    )
    .await?;
    Ok(())
}
