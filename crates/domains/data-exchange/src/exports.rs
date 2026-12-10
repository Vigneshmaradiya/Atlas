//! Server-side CSV exports of the main lists (ADR 0040). Each export is one SQL statement that returns text columns, run
//! on the caller's tenant transaction (so RLS scopes it). Capped at [`MAX_ROWS`]; beyond that the caller must narrow the
//! date range. Cells are made safe against spreadsheet formula injection, and one `export.completed` audit entry records
//! who exported what and how many rows.
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::NaiveDate;
use serde::Serialize;
use serde_json::json;
use sqlx::{PgConnection, Row};
use utoipa::ToSchema;

/// Most rows one export may carry.
pub const MAX_ROWS: usize = 50_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Export {
    Suppliers,
    Customers,
    Products,
    PurchaseOrders,
    SalesOrders,
    StockBalances,
    StockMovements,
    JournalLines,
    SupplierInvoices,
}

pub const ALL: [Export; 9] = [
    Export::Suppliers,
    Export::Customers,
    Export::Products,
    Export::PurchaseOrders,
    Export::SalesOrders,
    Export::StockBalances,
    Export::StockMovements,
    Export::JournalLines,
    Export::SupplierInvoices,
];

#[derive(Debug, Serialize, ToSchema)]
pub struct ExportInfo {
    /// Use in `GET /exports/{entity}`.
    pub entity: &'static str,
    pub label: &'static str,
    /// What the `from` and `to` filters apply to.
    pub date_field: &'static str,
    /// Permission needed to run it (the list's own read permission).
    pub permission: &'static str,
}

impl Export {
    pub fn parse(s: &str) -> Result<Self, ApiError> {
        ALL.into_iter()
            .find(|e| e.name() == s)
            .ok_or(ApiError::NotFound("export"))
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Suppliers => "suppliers",
            Self::Customers => "customers",
            Self::Products => "products",
            Self::PurchaseOrders => "purchase-orders",
            Self::SalesOrders => "sales-orders",
            Self::StockBalances => "stock-balances",
            Self::StockMovements => "stock-movements",
            Self::JournalLines => "journal-lines",
            Self::SupplierInvoices => "supplier-invoices",
        }
    }
    pub fn permission(self) -> &'static str {
        match self {
            Self::Suppliers => "supplier.read",
            Self::Customers => "customer.read",
            Self::Products => "product.read",
            Self::PurchaseOrders => "purchase_order.read",
            Self::SalesOrders => "sales_order.read",
            Self::StockBalances | Self::StockMovements => "stock.read",
            Self::JournalLines | Self::SupplierInvoices => "finance.read",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Suppliers => "Suppliers",
            Self::Customers => "Customers",
            Self::Products => "Products",
            Self::PurchaseOrders => "Purchase orders (one row per line)",
            Self::SalesOrders => "Sales orders",
            Self::StockBalances => "Stock balances",
            Self::StockMovements => "Stock movements",
            Self::JournalLines => "Journal lines",
            Self::SupplierInvoices => "Supplier invoices",
        }
    }
    fn date_field(self) -> &'static str {
        match self {
            Self::Suppliers | Self::Customers | Self::Products => "created date",
            Self::PurchaseOrders | Self::SalesOrders => "order date",
            Self::StockBalances => "last updated date",
            Self::StockMovements => "movement date",
            Self::JournalLines => "entry date",
            Self::SupplierInvoices => "invoice date",
        }
    }
    pub fn info(self) -> ExportInfo {
        ExportInfo {
            entity: self.name(),
            label: self.label(),
            date_field: self.date_field(),
            permission: self.permission(),
        }
    }
    /// Column headers and the statement. `$1`/`$2` are the optional from/to dates, `$3` the row limit; every selected
    /// column is text so the cell code needs no type knowledge.
    fn query(self) -> (&'static [&'static str], &'static str) {
        match self {
            Self::Suppliers => (
                &["code", "name", "email", "phone", "active", "created_at"],
                "SELECT code, name, email, phone, active::text, created_at::date::text FROM suppliers
                 WHERE ($1::date IS NULL OR created_at::date >= $1) AND ($2::date IS NULL OR created_at::date <= $2)
                 ORDER BY code LIMIT $3",
            ),
            Self::Customers => (
                &["code", "name", "email", "phone", "payment_terms_days", "credit_limit", "active", "created_at"],
                "SELECT code, name, email, phone, payment_terms_days::text, credit_limit::text, active::text, created_at::date::text FROM customers
                 WHERE ($1::date IS NULL OR created_at::date >= $1) AND ($2::date IS NULL OR created_at::date <= $2)
                 ORDER BY code LIMIT $3",
            ),
            Self::Products => (
                &["sku", "name", "unit", "active", "created_at"],
                "SELECT p.sku, p.name, u.code, p.active::text, p.created_at::date::text FROM products p
                 JOIN units_of_measure u ON u.tenant_id = p.tenant_id AND u.id = p.uom_id
                 WHERE ($1::date IS NULL OR p.created_at::date >= $1) AND ($2::date IS NULL OR p.created_at::date <= $2)
                 ORDER BY p.sku LIMIT $3",
            ),
            Self::PurchaseOrders => (
                &["number", "status", "order_date", "expected_date", "supplier_code", "supplier_name", "warehouse_code", "currency",
                  "line_no", "sku", "quantity", "unit_price", "line_total", "received_quantity"],
                "SELECT o.number, o.status, o.order_date::text, o.expected_date::text, s.code, s.name, w.code, o.currency,
                        l.line_no::text, p.sku, l.quantity::text, l.unit_price::text, l.line_total::text, l.received_quantity::text
                 FROM purchase_orders o
                 JOIN suppliers s ON s.tenant_id = o.tenant_id AND s.id = o.supplier_id
                 JOIN warehouses w ON w.tenant_id = o.tenant_id AND w.id = o.warehouse_id
                 LEFT JOIN purchase_order_lines l ON l.tenant_id = o.tenant_id AND l.purchase_order_id = o.id
                 LEFT JOIN products p ON p.tenant_id = l.tenant_id AND p.id = l.product_id
                 WHERE ($1::date IS NULL OR o.order_date >= $1) AND ($2::date IS NULL OR o.order_date <= $2)
                 ORDER BY o.number, l.line_no LIMIT $3",
            ),
            Self::SalesOrders => (
                &["number", "status", "order_date", "delivery_date", "customer_code", "customer_name", "warehouse_code", "currency", "total"],
                "SELECT o.number, o.status, o.order_date::text, o.delivery_date::text, c.code, c.name, w.code, o.currency,
                        (SELECT COALESCE(sum(l.line_total), 0) FROM sales_order_lines l WHERE l.tenant_id = o.tenant_id AND l.sales_order_id = o.id)::text
                 FROM sales_orders o
                 JOIN customers c ON c.tenant_id = o.tenant_id AND c.id = o.customer_id
                 JOIN warehouses w ON w.tenant_id = o.tenant_id AND w.id = o.warehouse_id
                 WHERE ($1::date IS NULL OR o.order_date >= $1) AND ($2::date IS NULL OR o.order_date <= $2)
                 ORDER BY o.number LIMIT $3",
            ),
            Self::StockBalances => (
                &["warehouse_code", "sku", "product_name", "quantity", "updated_at"],
                "SELECT w.code, p.sku, p.name, b.quantity::text, b.updated_at::date::text FROM stock_balances b
                 JOIN warehouses w ON w.tenant_id = b.tenant_id AND w.id = b.warehouse_id
                 JOIN products p ON p.tenant_id = b.tenant_id AND p.id = b.product_id
                 WHERE ($1::date IS NULL OR b.updated_at::date >= $1) AND ($2::date IS NULL OR b.updated_at::date <= $2)
                 ORDER BY w.code, p.sku LIMIT $3",
            ),
            Self::StockMovements => (
                &["moved_at", "warehouse_code", "sku", "quantity", "movement_type", "source_type", "source_id", "unit_cost"],
                "SELECT m.created_at::text, w.code, p.sku, m.quantity::text, m.movement_type, m.source_type, m.source_id::text, m.unit_cost::text
                 FROM stock_movements m
                 JOIN warehouses w ON w.tenant_id = m.tenant_id AND w.id = m.warehouse_id
                 JOIN products p ON p.tenant_id = m.tenant_id AND p.id = m.product_id
                 WHERE ($1::date IS NULL OR m.created_at::date >= $1) AND ($2::date IS NULL OR m.created_at::date <= $2)
                 ORDER BY m.created_at, m.id LIMIT $3",
            ),
            Self::JournalLines => (
                &["entry_number", "entry_date", "status", "currency", "memo", "line_no", "account_code", "account_name", "debit", "credit",
                  "description", "cost_centre_code"],
                "SELECT e.number, e.entry_date::text, e.status, e.currency, e.memo, l.line_no::text, a.code, a.name,
                        l.debit::text, l.credit::text, l.description, cc.code
                 FROM journal_lines l
                 JOIN journal_entries e ON e.tenant_id = l.tenant_id AND e.id = l.entry_id
                 JOIN accounts a ON a.tenant_id = l.tenant_id AND a.id = l.account_id
                 LEFT JOIN cost_centres cc ON cc.tenant_id = l.tenant_id AND cc.id = l.cost_centre_id
                 WHERE ($1::date IS NULL OR e.entry_date >= $1) AND ($2::date IS NULL OR e.entry_date <= $2)
                 ORDER BY e.number, l.line_no LIMIT $3",
            ),
            Self::SupplierInvoices => (
                &["number", "supplier_invoice_number", "supplier_code", "purchase_order", "invoice_date", "due_date", "currency", "status",
                  "subtotal", "tax_total", "total"],
                "SELECT i.number, i.supplier_invoice_number, s.code, o.number, i.invoice_date::text, i.due_date::text, i.currency, i.status,
                        i.subtotal::text, i.tax_total::text, i.total::text
                 FROM supplier_invoices i
                 JOIN suppliers s ON s.tenant_id = i.tenant_id AND s.id = i.supplier_id
                 JOIN purchase_orders o ON o.tenant_id = i.tenant_id AND o.id = i.purchase_order_id
                 WHERE ($1::date IS NULL OR i.invoice_date >= $1) AND ($2::date IS NULL OR i.invoice_date <= $2)
                 ORDER BY i.number LIMIT $3",
            ),
        }
    }
}

/// One CSV cell. Quotes are doubled and a cell with a comma, quote or line break is wrapped. Text that starts with `=`,
/// `+`, `@`, a tab or CR (or `-` unless it is a plain negative number) would run as a formula in a spreadsheet, so it gets
/// a leading apostrophe. Same rule as `csvCell` in the web app.
pub fn csv_cell(v: &str) -> String {
    let plain_negative = v.strip_prefix('-').is_some_and(|n| {
        let (int, frac) = n
            .split_once('.')
            .map_or((n, Some("0")), |(a, b)| (a, Some(b)));
        !int.is_empty()
            && int.bytes().all(|b| b.is_ascii_digit())
            && frac.is_some_and(|f| f.bytes().all(|b| b.is_ascii_digit()) && !f.is_empty())
    });
    let risky =
        v.starts_with(['=', '+', '@', '\t', '\r']) || (v.starts_with('-') && !plain_negative);
    let s = if risky { format!("'{v}") } else { v.to_owned() };
    if s.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

#[derive(Debug, Default, serde::Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ExportParams {
    /// First date to include (inclusive), `YYYY-MM-DD`. What it filters on is listed by `GET /exports`.
    pub from: Option<NaiveDate>,
    /// Last date to include (inclusive).
    pub to: Option<NaiveDate>,
}

pub struct Exported {
    pub file_name: String,
    /// UTF-8 CSV with a byte-order mark so Excel reads it correctly.
    pub csv: String,
    pub rows: usize,
}

/// Runs the export and writes the `export.completed` audit entry on the same connection; the caller commits.
pub async fn run(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    e: Export,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> Result<Exported, ApiError> {
    if from.zip(to).is_some_and(|(f, t)| f > t) {
        return Err(ApiError::Validation("from must not be after to".into()));
    }
    let (headers, sql) = e.query();
    let rows = sqlx::query(sql)
        .bind(from)
        .bind(to)
        .bind(MAX_ROWS as i64 + 1)
        .fetch_all(&mut *c)
        .await?;
    if rows.len() > MAX_ROWS {
        return Err(ApiError::Validation(format!(
            "more than {MAX_ROWS} rows match; narrow the date range and export in parts"
        )));
    }
    let mut csv = String::from('\u{feff}');
    csv.push_str(
        &headers
            .iter()
            .map(|h| csv_cell(h))
            .collect::<Vec<_>>()
            .join(","),
    );
    csv.push_str("\r\n");
    for r in &rows {
        let cells = (0..headers.len())
            .map(|i| {
                Ok(csv_cell(
                    &r.try_get::<Option<String>, _>(i)?.unwrap_or_default(),
                ))
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()?;
        csv.push_str(&cells.join(","));
        csv.push_str("\r\n");
    }
    atlas_audit::record(
        c,
        atlas_audit::Entry {
            actor: Some(actor.user_id),
            action: "export.completed",
            entity_type: "export",
            entity_id: None,
            request_id: Some(actor.request_id),
            metadata: json!({ "entity": e.name(), "rows": rows.len(), "from": from, "to": to }),
        },
    )
    .await?;
    Ok(Exported {
        file_name: format!("{}.csv", e.name()),
        csv,
        rows: rows.len(),
    })
}
