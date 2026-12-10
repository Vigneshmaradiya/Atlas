//! Global search (ADR 0039): one query box over the documents and master data a user may read. Each kind of record has
//! the permission that lets the user list it elsewhere; a kind the caller may not read is not even queried. Runs on a
//! tenant transaction, so RLS scopes every query to the organisation.
use atlas_errors::{validate::like_pattern, ApiError};
use serde::Serialize;
use sqlx::PgConnection;
use std::collections::HashSet;
use utoipa::ToSchema;
use uuid::Uuid;

pub const MIN_CHARS: usize = 2;
pub const MAX_CHARS: usize = 80;
const PER_TYPE: i64 = 5;

#[derive(Debug, Serialize, ToSchema)]
pub struct Hit {
    pub id: Uuid,
    /// The number or code, e.g. `PO-000012`.
    pub label: String,
    /// What helps tell it apart: a name, the supplier, the status.
    pub hint: Option<String>,
    /// In-app path.
    pub link: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Group {
    /// Stable id of the record kind, e.g. `purchase_order`.
    pub kind: String,
    /// Heading to show, e.g. `Purchase orders`.
    pub heading: String,
    pub hits: Vec<Hit>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Results {
    pub groups: Vec<Group>,
}

/// kind, heading, permission, link prefix, SQL returning (id, label, hint) for `$1` = ILIKE pattern, `$2` = limit.
const KINDS: &[(&str, &str, &str, &str, &str)] = &[
    ("purchase_order", "Purchase orders", "purchase_order.read", "/purchase-orders/",
     "SELECT po.id, po.number, s.name || ' · ' || po.status FROM purchase_orders po JOIN suppliers s ON s.tenant_id = po.tenant_id AND s.id = po.supplier_id
      WHERE po.number ILIKE $1 OR s.name ILIKE $1 ORDER BY po.number DESC LIMIT $2"),
    ("requisition", "Requisitions", "requisition.read", "/requisitions/",
     "SELECT id, number, status FROM purchase_requisitions WHERE number ILIKE $1 ORDER BY number DESC LIMIT $2"),
    ("sales_order", "Sales orders", "sales_order.read", "/sales-orders/",
     "SELECT o.id, o.number, c.name || ' · ' || o.status FROM sales_orders o JOIN customers c ON c.tenant_id = o.tenant_id AND c.id = o.customer_id
      WHERE o.number ILIKE $1 OR c.name ILIKE $1 ORDER BY o.number DESC LIMIT $2"),
    ("quotation", "Quotations", "quotation.read", "/quotations/",
     "SELECT q.id, q.number, c.name || ' · ' || q.status FROM quotations q JOIN customers c ON c.tenant_id = q.tenant_id AND c.id = q.customer_id
      WHERE q.number ILIKE $1 OR c.name ILIKE $1 ORDER BY q.number DESC LIMIT $2"),
    ("delivery", "Deliveries", "delivery.read", "/deliveries/",
     "SELECT d.id, d.number, o.number FROM deliveries d JOIN sales_orders o ON o.tenant_id = d.tenant_id AND o.id = d.sales_order_id
      WHERE d.number ILIKE $1 ORDER BY d.number DESC LIMIT $2"),
    ("supplier_invoice", "Supplier invoices", "finance.read", "/supplier-invoices/",
     "SELECT i.id, i.number, s.name || ' · ' || i.supplier_invoice_number FROM supplier_invoices i JOIN suppliers s ON s.tenant_id = i.tenant_id AND s.id = i.supplier_id
      WHERE i.number ILIKE $1 OR i.supplier_invoice_number ILIKE $1 ORDER BY i.number DESC LIMIT $2"),
    ("journal_entry", "Journals", "finance.read", "/journal-entries/",
     "SELECT id, number, memo FROM journal_entries WHERE number ILIKE $1 OR memo ILIKE $1 ORDER BY number DESC LIMIT $2"),
    ("production_order", "Production orders", "production_order.read", "/production-orders/",
     "SELECT o.id, o.number, p.sku || ' · ' || o.status FROM production_orders o JOIN products p ON p.tenant_id = o.tenant_id AND p.id = o.product_id
      WHERE o.number ILIKE $1 OR p.sku ILIKE $1 OR p.name ILIKE $1 ORDER BY o.number DESC LIMIT $2"),
    ("supplier", "Suppliers", "supplier.read", "/suppliers/",
     "SELECT id, code, name FROM suppliers WHERE code ILIKE $1 OR name ILIKE $1 ORDER BY code LIMIT $2"),
    ("customer", "Customers", "customer.read", "/customers",
     "SELECT id, code, name FROM customers WHERE code ILIKE $1 OR name ILIKE $1 ORDER BY code LIMIT $2"),
    ("product", "Products", "product.read", "/products/",
     "SELECT id, sku, name FROM products WHERE sku ILIKE $1 OR name ILIKE $1 ORDER BY sku LIMIT $2"),
];

/// Matches of `q` (2-80 characters) in every kind of record the holder of `permissions` may read, at most five per kind.
pub async fn search(
    c: &mut PgConnection,
    permissions: &HashSet<String>,
    q: &str,
) -> Result<Results, ApiError> {
    let q = q.trim();
    let n = q.chars().count();
    if !(MIN_CHARS..=MAX_CHARS).contains(&n) {
        return Err(ApiError::Validation(format!(
            "search text must be {MIN_CHARS}-{MAX_CHARS} characters"
        )));
    }
    let pattern = like_pattern(Some(q)).expect("not blank");
    let mut groups = Vec::new();
    for (kind, heading, permission, link, sql) in KINDS {
        if !permissions.contains(*permission) {
            continue;
        }
        let rows: Vec<(Uuid, String, Option<String>)> = sqlx::query_as(*sql)
            .bind(&pattern)
            .bind(PER_TYPE)
            .fetch_all(&mut *c)
            .await?;
        if rows.is_empty() {
            continue;
        }
        let hits = rows
            .into_iter()
            .map(|(id, label, hint)| Hit {
                // A customer has no page of its own yet: the hit opens the customer list.
                link: if *kind == "customer" {
                    (*link).to_string()
                } else {
                    format!("{link}{id}")
                },
                id,
                label,
                hint,
            })
            .collect();
        groups.push(Group {
            kind: (*kind).into(),
            heading: (*heading).into(),
            hits,
        });
    }
    Ok(Results { groups })
}
