//! Global search: one query box over the documents and master data a user may read. Each kind of record has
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
    ("customer_invoice", "Customer invoices", "customer_invoice.read", "/customer-invoices/",
     "SELECT i.id, i.number, c.name || ' · ' || i.status FROM customer_invoices i JOIN customers c ON c.tenant_id = i.tenant_id AND c.id = i.customer_id
      WHERE i.number ILIKE $1 OR i.credit_note_number ILIKE $1 OR c.name ILIKE $1 ORDER BY i.number DESC LIMIT $2"),
    ("customer_receipt", "Customer receipts", "customer_invoice.read", "/customer-receipts",
     "SELECT r.id, r.number, c.name || ' · ' || r.status FROM customer_receipts r JOIN customers c ON c.tenant_id = r.tenant_id AND c.id = r.customer_id
      WHERE r.number ILIKE $1 OR r.reference ILIKE $1 OR c.name ILIKE $1 ORDER BY r.number DESC LIMIT $2"),
    ("supplier_payment", "Supplier payments", "finance.read", "/supplier-payments",
     "SELECT p.id, p.number, s.name || ' · ' || p.status FROM supplier_payments p JOIN suppliers s ON s.tenant_id = p.tenant_id AND s.id = p.supplier_id
      WHERE p.number ILIKE $1 OR p.reference ILIKE $1 OR s.name ILIKE $1 ORDER BY p.number DESC LIMIT $2"),
    ("incoming_order", "Incoming orders", "partner.read", "/incoming-orders/",
     "SELECT o.id, o.buyer_po_number, c.name || ' · ' || o.status FROM incoming_orders o JOIN customers c ON c.tenant_id = o.tenant_id AND c.id = o.customer_id
      WHERE o.buyer_po_number ILIKE $1 OR c.name ILIKE $1 ORDER BY o.created_at DESC LIMIT $2"),
    ("stock_transfer", "Stock transfers", "stock.read", "/stock-transfers/",
     "SELECT t.id, t.number, f.code || ' → ' || d.code FROM stock_transfers t JOIN warehouses f ON f.tenant_id = t.tenant_id AND f.id = t.from_warehouse_id
      JOIN warehouses d ON d.tenant_id = t.tenant_id AND d.id = t.to_warehouse_id WHERE t.number ILIKE $1 ORDER BY t.number DESC LIMIT $2"),
    ("stock_count", "Stock counts", "stock.read", "/stock-counts/",
     "SELECT c.id, c.number, w.code || ' · ' || c.status FROM stock_counts c JOIN warehouses w ON w.tenant_id = c.tenant_id AND w.id = c.warehouse_id
      WHERE c.number ILIKE $1 ORDER BY c.number DESC LIMIT $2"),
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
    ("bom", "Bills of materials", "bom.read", "/boms",
     "SELECT b.id, p.sku || ' v' || b.version, p.name FROM boms b JOIN products p ON p.tenant_id = b.tenant_id AND p.id = b.product_id
      WHERE p.sku ILIKE $1 OR p.name ILIKE $1 OR b.note ILIKE $1 ORDER BY p.sku, b.version DESC LIMIT $2"),
    ("warehouse", "Warehouses", "warehouse.read", "/warehouses",
     "SELECT id, code, name FROM warehouses WHERE code ILIKE $1 OR name ILIKE $1 ORDER BY code LIMIT $2"),
    ("account", "Accounts", "finance.read", "/accounts",
     "SELECT id, code, name FROM accounts WHERE code ILIKE $1 OR name ILIKE $1 ORDER BY code LIMIT $2"),
    ("cost_centre", "Cost centres", "cost_centre.read", "/cost-centres",
     "SELECT id, code, name FROM cost_centres WHERE code ILIKE $1 OR name ILIKE $1 ORDER BY code LIMIT $2"),
    ("tax_code", "Tax codes", "tax_code.read", "/tax-codes",
     "SELECT id, code, name FROM tax_codes WHERE code ILIKE $1 OR name ILIKE $1 ORDER BY code LIMIT $2"),
    ("company", "Companies", "company.read", "/companies",
     "SELECT id, name, NULL::text FROM companies WHERE name ILIKE $1 ORDER BY name LIMIT $2"),
    ("partner", "Partners", "partner.read", "/partners",
     "SELECT id, counterparty_name, local_kind || ' · ' || status FROM partner_links WHERE counterparty_name ILIKE $1 ORDER BY counterparty_name LIMIT $2"),
    // A person finds their own reports and everyone's shared ones, the same set the Reports page lists; `$3` is the caller.
    ("report", "Reports", "report.read", "/reports?open=",
     "SELECT id, name, 'Saved report' FROM saved_reports WHERE name ILIKE $1 AND (owner_id = $3 OR shared) ORDER BY lower(name) LIMIT $2"),
    ("user", "People", "user.read", "/users",
     "SELECT id, COALESCE(display_name, email, 'Unnamed'), email FROM users WHERE display_name ILIKE $1 OR email ILIKE $1 ORDER BY COALESCE(display_name, email) LIMIT $2"),
    ("role", "Roles", "role.read", "/roles",
     "SELECT id, name, CASE WHEN standard THEN 'Standard role' ELSE 'Custom role' END FROM roles WHERE name ILIKE $1 ORDER BY name LIMIT $2"),
    ("custom_field", "Custom fields", "custom_field.write", "/custom-fields",
     "SELECT id, label, entity || ' · ' || key FROM custom_field_definitions WHERE label ILIKE $1 OR key ILIKE $1 ORDER BY label LIMIT $2"),
    // The address is matched and shown without its query string, which may carry a token.
    ("webhook", "Webhooks", "webhook.manage", "/webhooks",
     "SELECT id, COALESCE(description, split_part(url, '?', 1)), split_part(url, '?', 1) FROM webhook_endpoints
      WHERE description ILIKE $1 OR split_part(url, '?', 1) ILIKE $1 ORDER BY COALESCE(description, url) LIMIT $2"),
];

/// Matches are plain `ILIKE` scans: fine for tens of thousands of rows per kind (shortcut: add `pg_trgm` GIN indexes if a table grows far beyond that).
/// Matches of `q` (2-80 characters) in every kind of record the holder of `permissions` may read, at most five per kind.
pub async fn search(
    c: &mut PgConnection,
    permissions: &HashSet<String>,
    user_id: Uuid,
    q: &str,
) -> Result<Results, ApiError> {
    let q = q.trim();
    let n = q.chars().count();
    if !(MIN_CHARS..=MAX_CHARS).contains(&n) {
        return Err(ApiError::Validation(format!(
            "search text must be {MIN_CHARS}-{MAX_CHARS} characters"
        )));
    }
    if q.chars().any(char::is_control) {
        return Err(ApiError::Validation(
            "search text must not contain control characters".into(),
        ));
    }
    let pattern = like_pattern(Some(q)).expect("not blank");
    let mut groups = Vec::new();
    for (kind, heading, permission, link, sql) in KINDS {
        if !permissions.contains(*permission) {
            continue;
        }
        let query = sqlx::query_as(*sql).bind(&pattern).bind(PER_TYPE);
        let rows: Vec<(Uuid, String, Option<String>)> = if sql.contains("$3") {
            query.bind(user_id).fetch_all(&mut *c).await?
        } else {
            query.fetch_all(&mut *c).await?
        };
        if rows.is_empty() {
            continue;
        }
        let hits = rows
            .into_iter()
            .map(|(id, label, hint)| Hit {
                // A prefix ending in "/" or "=" opens the record itself; the others open their list.
                link: if link.ends_with('/') || link.ends_with('=') {
                    format!("{link}{id}")
                } else {
                    (*link).to_string()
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
