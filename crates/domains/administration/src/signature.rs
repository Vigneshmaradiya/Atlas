//! A person's own signature image. Set and removed only for the acting user; read back only through
//! document-scoped endpoints in the API, which release it for people who prepared or approved that document.
use crate::audit;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

/// The largest signature accepted, in bytes.
pub const MAX_SIGNATURE_BYTES: usize = 200 * 1024;

/// The image type, read from the bytes (never from a header): PNG or JPEG, 1 byte to 200 KB.
pub fn sniff_signature(bytes: &[u8]) -> Result<&'static str, ApiError> {
    if bytes.is_empty() {
        return Err(ApiError::Validation("the signature is empty".into()));
    }
    if bytes.len() > MAX_SIGNATURE_BYTES {
        return Err(ApiError::Validation(
            "the signature must be at most 200 KB".into(),
        ));
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Ok("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Ok("image/jpeg")
    } else {
        Err(ApiError::Validation(
            "the signature must be a PNG or JPEG image".into(),
        ))
    }
}

/// Stores the caller's own signature, replacing any earlier one. Audited in the same transaction.
pub async fn set_own(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    bytes: &[u8],
) -> Result<(), ApiError> {
    let kind = sniff_signature(bytes)?;
    sqlx::query(
        "INSERT INTO user_signatures (tenant_id, user_id, content_type, bytes)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3)
         ON CONFLICT (tenant_id, user_id) DO UPDATE SET content_type = $2, bytes = $3, updated_at = now()",
    )
    .bind(actor.user_id)
    .bind(kind)
    .bind(bytes)
    .execute(&mut *c)
    .await?;
    audit(
        c,
        actor,
        "user.signature_set",
        actor.user_id,
        serde_json::json!({ "content_type": kind, "size": bytes.len() }),
    )
    .await
}

/// Removes the caller's own signature; 404 when there is none.
pub async fn remove_own(c: &mut PgConnection, actor: &Actor<'_>) -> Result<(), ApiError> {
    let n = sqlx::query("DELETE FROM user_signatures WHERE user_id = $1")
        .bind(actor.user_id)
        .execute(&mut *c)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(ApiError::NotFound("signature"));
    }
    audit(
        c,
        actor,
        "user.signature_removed",
        actor.user_id,
        serde_json::json!({}),
    )
    .await
}

/// One person's stored signature (content type and bytes). Callers must already have decided the viewer may see it.
pub async fn get(c: &mut PgConnection, user: Uuid) -> Result<Option<(String, Vec<u8>)>, ApiError> {
    Ok(
        sqlx::query_as("SELECT content_type, bytes FROM user_signatures WHERE user_id = $1")
            .bind(user)
            .fetch_optional(c)
            .await?,
    )
}

/// The documents that print a "Signed by" block (besides purchase orders, whose approvers come from the approval engine).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocKind {
    Requisition,
    SupplierInvoice,
    CustomerInvoice,
    Quotation,
    SalesOrder,
    Journal,
    GoodsReceipt,
    StockTransfer,
    StockCount,
}

impl DocKind {
    /// The name used in the URL.
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "requisition" => Self::Requisition,
            "supplier-invoice" => Self::SupplierInvoice,
            "customer-invoice" => Self::CustomerInvoice,
            "quotation" => Self::Quotation,
            "sales-order" => Self::SalesOrder,
            "journal" => Self::Journal,
            "goods-receipt" => Self::GoodsReceipt,
            "stock-transfer" => Self::StockTransfer,
            "stock-count" => Self::StockCount,
            _ => return None,
        })
    }

    /// The permission that lets someone open this document, and so see who signed it.
    pub fn read_permission(self) -> &'static str {
        match self {
            Self::Requisition => "requisition.read",
            Self::SupplierInvoice | Self::Journal => "finance.read",
            Self::CustomerInvoice => "customer_invoice.read",
            Self::Quotation => "quotation.read",
            Self::SalesOrder => "sales_order.read",
            Self::GoodsReceipt => "purchase_order.read",
            Self::StockTransfer | Self::StockCount => "stock.read",
        }
    }

    fn table(self) -> &'static str {
        match self {
            Self::Requisition => "purchase_requisitions",
            Self::SupplierInvoice => "supplier_invoices",
            Self::CustomerInvoice => "customer_invoices",
            Self::Quotation => "quotations",
            Self::SalesOrder => "sales_orders",
            Self::Journal => "journal_entries",
            Self::GoodsReceipt => "goods_receipts",
            Self::StockTransfer => "stock_transfers",
            Self::StockCount => "stock_counts",
        }
    }

    /// `(user, action, when)` rows from the record's own trail: the creator, and whoever the record (or the audit log)
    /// says approved, posted, received or reversed it. Never a name anyone typed. `$1` is the document id.
    /// Actions: `prepared`, `approved`, `posted`, `reversed`.
    fn trail(self) -> &'static str {
        match self {
            Self::Requisition => {
                "SELECT created_by, 'prepared', created_at FROM purchase_requisitions WHERE id = $1
                 UNION ALL SELECT approved_by, 'approved', approved_at FROM purchase_requisition_approvals WHERE requisition_id = $1
                 UNION ALL SELECT decided_by, 'approved', decided_at FROM purchase_requisitions r
                   WHERE id = $1 AND status IN ('approved', 'converted') AND decided_by IS NOT NULL
                     AND NOT EXISTS (SELECT 1 FROM purchase_requisition_approvals a WHERE a.requisition_id = r.id AND a.approved_by = r.decided_by)"
            }
            Self::SupplierInvoice => {
                "SELECT created_by, 'prepared', created_at FROM supplier_invoices WHERE id = $1
                 UNION ALL SELECT posted_by, 'posted', posted_at FROM supplier_invoices WHERE id = $1 AND posted_by IS NOT NULL"
            }
            Self::CustomerInvoice => {
                "SELECT created_by, 'prepared', created_at FROM customer_invoices WHERE id = $1
                 UNION ALL SELECT posted_by, 'posted', posted_at FROM customer_invoices WHERE id = $1 AND posted_by IS NOT NULL"
            }
            // A quotation has no approver column: the person who sent it to the customer is in the audit log.
            Self::Quotation => {
                "SELECT created_by, 'prepared', created_at FROM quotations WHERE id = $1
                 UNION ALL (SELECT actor_user_id, 'approved', created_at FROM audit_logs
                   WHERE entity_type = 'quotation' AND entity_id = $1 AND action = 'quotation.sent' AND actor_user_id IS NOT NULL
                   ORDER BY created_at DESC LIMIT 1)"
            }
            Self::SalesOrder => {
                "SELECT created_by, 'prepared', created_at FROM sales_orders WHERE id = $1
                 UNION ALL SELECT confirmed_by, 'approved', confirmed_at FROM sales_orders WHERE id = $1 AND confirmed_by IS NOT NULL"
            }
                        // A reversing entry's creator is the reverser, shown on it and on the entry it reverses.
            Self::Journal => {
                "SELECT created_by, 'prepared', created_at FROM journal_entries WHERE id = $1
                 UNION ALL SELECT created_by, 'reversed', created_at FROM journal_entries WHERE id = $1 AND reverses_id IS NOT NULL
                 UNION ALL SELECT posted_by, 'posted', posted_at FROM journal_entries WHERE id = $1 AND posted_by IS NOT NULL
                 UNION ALL SELECT created_by, 'reversed', created_at FROM journal_entries WHERE reverses_id = $1"
            }
            Self::GoodsReceipt => "SELECT received_by, 'prepared', received_at FROM goods_receipts WHERE id = $1",
            // Posted the moment it is created.
            Self::StockTransfer => "SELECT created_by, 'prepared', created_at FROM stock_transfers WHERE id = $1",
            Self::StockCount => {
                "SELECT created_by, 'prepared', created_at FROM stock_counts WHERE id = $1
                 UNION ALL SELECT posted_by, 'posted', posted_at FROM stock_counts WHERE id = $1 AND posted_by IS NOT NULL"
            }
        }
    }
}

/// Someone who signed a document, in the role the record says they had.
#[derive(Debug, Serialize, ToSchema)]
pub struct DocSigner {
    pub user_id: Uuid,
    pub name: String,
    /// Their role names, sorted; empty when they have none.
    pub roles: Vec<String>,
    /// `prepared`, `approved`, `posted` or `reversed`.
    pub action: String,
    pub at: DateTime<Utc>,
    /// True when this person has a signature image on file; fetch it from the document's signer endpoint.
    pub has_signature: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DocSigners {
    /// Oldest first. Empty never happens for an existing document: the creator is always there.
    pub signers: Vec<DocSigner>,
}

/// Who prepared, approved, posted or reversed one document, from the record itself and the audit log; 404 when the
/// document does not exist for this tenant. The caller must already have checked `kind.read_permission()`.
pub async fn document_signers(
    c: &mut PgConnection,
    kind: DocKind,
    id: Uuid,
) -> Result<DocSigners, ApiError> {
    // The table name is one of nine constants, never input.
    let exists: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT EXISTS (SELECT 1 FROM {} WHERE id = $1)",
        kind.table()
    )))
    .bind(id)
    .fetch_one(&mut *c)
    .await?;
    if !exists {
        return Err(ApiError::NotFound("document"));
    }
    let mut rows: Vec<(Option<Uuid>, String, Option<DateTime<Utc>>)> = sqlx::query_as(kind.trail())
        .bind(id)
        .fetch_all(&mut *c)
        .await?;
    // Same-instant entries keep the natural order: prepared, approved, posted, reversed.
    let rank = |a: &str| {
        ["prepared", "approved", "posted", "reversed"]
            .iter()
            .position(|x| *x == a)
    };
    rows.sort_by_key(|r| (r.2, rank(&r.1)));
    let mut signers = Vec::with_capacity(rows.len());
    for (user_id, action, at) in rows {
        let (Some(user_id), Some(at)) = (user_id, at) else {
            continue;
        };
        let (name, roles, has_signature): (Option<String>, Vec<String>, bool) = sqlx::query_as(
            "SELECT COALESCE(u.display_name, u.email),
                    COALESCE((SELECT array_agg(r.name ORDER BY r.name) FROM user_roles ur JOIN roles r ON r.tenant_id = ur.tenant_id AND r.id = ur.role_id WHERE ur.user_id = u.id), '{}'),
                    EXISTS (SELECT 1 FROM user_signatures s WHERE s.user_id = u.id)
             FROM users u WHERE u.id = $1",
        )
        .bind(user_id)
        .fetch_one(&mut *c)
        .await?;
        signers.push(DocSigner {
            user_id,
            name: name.unwrap_or_default(),
            roles,
            action,
            at,
            has_signature,
        });
    }
    Ok(DocSigners { signers })
}
