//! Report engine (ADR 0045). A fixed catalogue of named datasets; a request picks dimensions, measures, filters and a sort
//! from a dataset's own lists. SQL text only ever comes from those static lists. Filter values are parsed and bound.
use atlas_errors::ApiError;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, QueryBuilder, Row};
use std::collections::HashSet;
use utoipa::ToSchema;
use uuid::Uuid;

const MAX_DIMENSIONS: usize = 3;
const MAX_MEASURES: usize = 6;
const MAX_FILTERS: usize = 10;
const MAX_VALUES: usize = 50;
pub const DEFAULT_LIMIT: i64 = 200;
pub const MAX_LIMIT: i64 = 1000;

#[derive(Clone, Copy, PartialEq)]
enum FKind {
    Date,
    Text,
    Uuid,
}

struct Dim(&'static str, &'static str, &'static str); // key, label, SQL
struct Measure(&'static str, &'static str, &'static str, &'static str); // key, label, kind, SQL
struct Filter(
    &'static str,
    &'static str,
    FKind,
    &'static str,
    &'static [&'static str],
); // key, label, kind, SQL, allowed values (empty: any)

struct Dataset {
    key: &'static str,
    label: &'static str,
    description: &'static str,
    permission: &'static str,
    from: &'static str,
    dims: &'static [Dim],
    measures: &'static [Measure],
    filters: &'static [Filter],
}

const BOOL: &[&str] = &["true", "false"];

macro_rules! joined {
    ($t:literal, $a:literal, $on:literal) => {
        concat!(" JOIN ", $t, " ", $a, " ON ", $a, ".tenant_id = ", $on)
    };
}

// The open amount per invoice: posted invoices less posted payments/receipts, as the aging screens compute it.
const AP_FROM: &str = concat!(
    "supplier_invoices i",
    joined!("suppliers", "s", "i.tenant_id AND s.id = i.supplier_id"),
    joined!("companies", "c", "i.tenant_id AND c.id = i.company_id"),
    " CROSS JOIN LATERAL (SELECT COALESCE(sum(a.amount), 0) AS paid FROM payment_allocations a
        JOIN supplier_payments p ON p.tenant_id = a.tenant_id AND p.id = a.payment_id
        WHERE a.tenant_id = i.tenant_id AND a.invoice_id = i.id AND p.status = 'posted') pd"
);
const AR_FROM: &str = concat!(
    "customer_invoices i",
    joined!("customers", "s", "i.tenant_id AND s.id = i.customer_id"),
    joined!("companies", "c", "i.tenant_id AND c.id = i.company_id"),
    " CROSS JOIN LATERAL (SELECT COALESCE(sum(a.amount), 0) AS paid FROM receipt_allocations a
        JOIN customer_receipts r ON r.tenant_id = a.tenant_id AND r.id = a.receipt_id
        WHERE a.tenant_id = i.tenant_id AND a.invoice_id = i.id AND r.status = 'posted') pd"
);
const AGING: &str = "CASE WHEN i.status <> 'posted' OR i.total <= pd.paid THEN 'Not open'
    WHEN i.due_date >= current_date THEN '1 Current' WHEN current_date - i.due_date <= 30 THEN '2 1-30 days'
    WHEN current_date - i.due_date <= 60 THEN '3 31-60 days' ELSE '4 61+ days' END";
const IS_OPEN: &str = "(i.status = 'posted' AND i.total > pd.paid)::text";
const INV_STATUS_AP: &[&str] = &["draft", "posted", "cancelled"];
const INV_STATUS_AR: &[&str] = &["draft", "posted", "void"];

static DATASETS: &[Dataset] = &[
    Dataset {
        key: "purchase_orders",
        label: "Purchase orders",
        description: "One row per order line. Spend is the sum of line totals.",
        permission: "purchase_order.read",
        from: concat!(
            "purchase_orders o JOIN purchase_order_lines l ON l.tenant_id = o.tenant_id AND l.purchase_order_id = o.id",
            joined!("suppliers", "s", "o.tenant_id AND s.id = o.supplier_id"),
            joined!("warehouses", "w", "o.tenant_id AND w.id = o.warehouse_id"),
            joined!("products", "p", "o.tenant_id AND p.id = l.product_id"),
            joined!("companies", "c", "o.tenant_id AND c.id = o.company_id")
        ),
        dims: &[
            Dim("status", "Status", "o.status"),
            Dim("supplier", "Supplier", "s.name"),
            Dim("month", "Month", "to_char(o.order_date, 'YYYY-MM')"),
            Dim("warehouse", "Warehouse", "w.name"),
            Dim("product", "Product", "p.name"),
            Dim("currency", "Currency", "o.currency"),
            Dim("company", "Company", "c.name"),
        ],
        measures: &[
            Measure("orders", "Orders", "count", "count(DISTINCT o.id)"),
            Measure("lines", "Lines", "count", "count(*)"),
            Measure("spend", "Spend", "amount", "COALESCE(sum(l.line_total), 0)"),
            Measure("quantity", "Quantity", "quantity", "COALESCE(sum(l.quantity), 0)"),
            Measure("avg_line", "Average line", "amount", "COALESCE(round(avg(l.line_total), 2), 0)"),
        ],
        filters: &[
            Filter("order_date", "Order date", FKind::Date, "o.order_date", &[]),
            Filter("status", "Status", FKind::Text, "o.status", &["draft", "approved", "partially_received", "received", "cancelled"]),
            Filter("supplier_id", "Supplier", FKind::Uuid, "o.supplier_id", &[]),
            Filter("warehouse_id", "Warehouse", FKind::Uuid, "o.warehouse_id", &[]),
            Filter("company_id", "Company", FKind::Uuid, "o.company_id", &[]),
            Filter("currency", "Currency", FKind::Text, "o.currency", &[]),
        ],
    },
    Dataset {
        key: "supplier_invoices",
        label: "Supplier invoices",
        description: "One row per invoice. Open is posted invoices less posted payments.",
        permission: "finance.read",
        from: AP_FROM,
        dims: &[
            Dim("status", "Status", "i.status"),
            Dim("supplier", "Supplier", "s.name"),
            Dim("month", "Invoice month", "to_char(i.invoice_date, 'YYYY-MM')"),
            Dim("due_month", "Due month", "to_char(i.due_date, 'YYYY-MM')"),
            Dim("aging_bucket", "Aging bucket", AGING),
            Dim("currency", "Currency", "i.currency"),
            Dim("company", "Company", "c.name"),
        ],
        measures: &[
            Measure("invoices", "Invoices", "count", "count(*)"),
            Measure("total", "Total", "amount", "COALESCE(sum(i.total), 0)"),
            Measure("tax_total", "Tax", "amount", "COALESCE(sum(i.tax_total), 0)"),
            Measure("open", "Open", "amount", "COALESCE(sum(CASE WHEN i.status = 'posted' THEN i.total - pd.paid ELSE 0 END), 0)"),
            Measure("avg_total", "Average invoice", "amount", "COALESCE(round(avg(i.total), 2), 0)"),
        ],
        filters: &[
            Filter("invoice_date", "Invoice date", FKind::Date, "i.invoice_date", &[]),
            Filter("due_date", "Due date", FKind::Date, "i.due_date", &[]),
            Filter("status", "Status", FKind::Text, "i.status", INV_STATUS_AP),
            Filter("is_open", "Has open balance", FKind::Text, IS_OPEN, BOOL),
            Filter("supplier_id", "Supplier", FKind::Uuid, "i.supplier_id", &[]),
            Filter("company_id", "Company", FKind::Uuid, "i.company_id", &[]),
            Filter("currency", "Currency", FKind::Text, "i.currency", &[]),
        ],
    },
    Dataset {
        key: "sales_orders",
        label: "Sales orders",
        description: "One row per order line. Open quantity is ordered less delivered.",
        permission: "sales_order.read",
        from: concat!(
            "sales_orders o JOIN sales_order_lines l ON l.tenant_id = o.tenant_id AND l.sales_order_id = o.id",
            joined!("customers", "s", "o.tenant_id AND s.id = o.customer_id"),
            joined!("warehouses", "w", "o.tenant_id AND w.id = o.warehouse_id"),
            joined!("products", "p", "o.tenant_id AND p.id = l.product_id"),
            joined!("companies", "c", "o.tenant_id AND c.id = o.company_id")
        ),
        dims: &[
            Dim("status", "Status", "o.status"),
            Dim("customer", "Customer", "s.name"),
            Dim("month", "Month", "to_char(o.order_date, 'YYYY-MM')"),
            Dim("warehouse", "Warehouse", "w.name"),
            Dim("product", "Product", "p.name"),
            Dim("currency", "Currency", "o.currency"),
            Dim("company", "Company", "c.name"),
        ],
        measures: &[
            Measure("orders", "Orders", "count", "count(DISTINCT o.id)"),
            Measure("lines", "Lines", "count", "count(*)"),
            Measure("amount", "Amount", "amount", "COALESCE(sum(l.line_total), 0)"),
            Measure("quantity", "Quantity", "quantity", "COALESCE(sum(l.quantity), 0)"),
            Measure("open_quantity", "Open quantity", "quantity", "COALESCE(sum(l.quantity - l.delivered_quantity), 0)"),
            Measure("avg_line", "Average line", "amount", "COALESCE(round(avg(l.line_total), 2), 0)"),
        ],
        filters: &[
            Filter("order_date", "Order date", FKind::Date, "o.order_date", &[]),
            Filter("status", "Status", FKind::Text, "o.status", &["draft", "confirmed", "partially_delivered", "delivered", "cancelled"]),
            Filter("customer_id", "Customer", FKind::Uuid, "o.customer_id", &[]),
            Filter("warehouse_id", "Warehouse", FKind::Uuid, "o.warehouse_id", &[]),
            Filter("company_id", "Company", FKind::Uuid, "o.company_id", &[]),
            Filter("currency", "Currency", FKind::Text, "o.currency", &[]),
        ],
    },
    Dataset {
        key: "customer_invoices",
        label: "Customer invoices",
        description: "One row per invoice. Open is posted invoices less posted receipts.",
        permission: "customer_invoice.read",
        from: AR_FROM,
        dims: &[
            Dim("status", "Status", "i.status"),
            Dim("customer", "Customer", "s.name"),
            Dim("month", "Invoice month", "to_char(i.invoice_date, 'YYYY-MM')"),
            Dim("due_month", "Due month", "to_char(i.due_date, 'YYYY-MM')"),
            Dim("aging_bucket", "Aging bucket", AGING),
            Dim("currency", "Currency", "i.currency"),
            Dim("company", "Company", "c.name"),
        ],
        measures: &[
            Measure("invoices", "Invoices", "count", "count(*)"),
            Measure("total", "Total", "amount", "COALESCE(sum(i.total), 0)"),
            Measure("tax_total", "Tax", "amount", "COALESCE(sum(i.tax_total), 0)"),
            Measure("open", "Open", "amount", "COALESCE(sum(CASE WHEN i.status = 'posted' THEN i.total - pd.paid ELSE 0 END), 0)"),
            Measure("avg_total", "Average invoice", "amount", "COALESCE(round(avg(i.total), 2), 0)"),
        ],
        filters: &[
            Filter("invoice_date", "Invoice date", FKind::Date, "i.invoice_date", &[]),
            Filter("due_date", "Due date", FKind::Date, "i.due_date", &[]),
            Filter("status", "Status", FKind::Text, "i.status", INV_STATUS_AR),
            Filter("is_open", "Has open balance", FKind::Text, IS_OPEN, BOOL),
            Filter("customer_id", "Customer", FKind::Uuid, "i.customer_id", &[]),
            Filter("company_id", "Company", FKind::Uuid, "i.company_id", &[]),
            Filter("currency", "Currency", FKind::Text, "i.currency", &[]),
        ],
    },
    Dataset {
        key: "stock_movements",
        label: "Stock movements",
        description: "The append-only stock ledger. Quantity in is positive movements, out is negative.",
        permission: "stock.read",
        from: concat!(
            "stock_movements m",
            joined!("products", "p", "m.tenant_id AND p.id = m.product_id"),
            joined!("warehouses", "w", "m.tenant_id AND w.id = m.warehouse_id"),
            joined!("companies", "c", "m.tenant_id AND c.id = m.company_id")
        ),
        dims: &[
            Dim("movement_type", "Movement type", "m.movement_type"),
            Dim("source_type", "Source", "m.source_type"),
            Dim("warehouse", "Warehouse", "w.name"),
            Dim("product", "Product", "p.name"),
            Dim("month", "Month", "to_char(m.created_at AT TIME ZONE 'UTC', 'YYYY-MM')"),
            Dim("company", "Company", "c.name"),
        ],
        measures: &[
            Measure("movements", "Movements", "count", "count(*)"),
            Measure("net_quantity", "Net quantity", "quantity", "COALESCE(sum(m.quantity), 0)"),
            Measure("quantity_in", "Quantity in", "quantity", "COALESCE(sum(m.quantity) FILTER (WHERE m.quantity > 0), 0)"),
            Measure("quantity_out", "Quantity out", "quantity", "COALESCE(-sum(m.quantity) FILTER (WHERE m.quantity < 0), 0)"),
        ],
        filters: &[
            Filter("date", "Date", FKind::Date, "(m.created_at AT TIME ZONE 'UTC')::date", &[]),
            Filter("movement_type", "Movement type", FKind::Text, "m.movement_type", &[]),
            Filter("product_id", "Product", FKind::Uuid, "m.product_id", &[]),
            Filter("warehouse_id", "Warehouse", FKind::Uuid, "m.warehouse_id", &[]),
            Filter("company_id", "Company", FKind::Uuid, "m.company_id", &[]),
        ],
    },
    Dataset {
        key: "journal_lines",
        label: "Journal lines",
        description: "Ledger lines with their account and cost centre.",
        permission: "finance.read",
        from: concat!(
            "journal_lines jl JOIN journal_entries e ON e.tenant_id = jl.tenant_id AND e.id = jl.entry_id",
            joined!("accounts", "a", "jl.tenant_id AND a.id = jl.account_id"),
            " LEFT JOIN cost_centres cc ON cc.tenant_id = jl.tenant_id AND cc.id = jl.cost_centre_id",
            joined!("companies", "c", "e.tenant_id AND c.id = e.company_id")
        ),
        dims: &[
            Dim("account", "Account", "a.code || ' ' || a.name"),
            Dim("account_type", "Account type", "a.account_type"),
            Dim("cost_centre", "Cost centre", "cc.code || ' ' || cc.name"),
            Dim("month", "Month", "to_char(e.entry_date, 'YYYY-MM')"),
            Dim("status", "Entry status", "e.status"),
            Dim("currency", "Currency", "e.currency"),
            Dim("company", "Company", "c.name"),
        ],
        measures: &[
            Measure("lines", "Lines", "count", "count(*)"),
            Measure("debit", "Debit", "amount", "COALESCE(sum(jl.debit), 0)"),
            Measure("credit", "Credit", "amount", "COALESCE(sum(jl.credit), 0)"),
            Measure("net", "Net (debit less credit)", "amount", "COALESCE(sum(jl.debit - jl.credit), 0)"),
        ],
        filters: &[
            Filter("entry_date", "Entry date", FKind::Date, "e.entry_date", &[]),
            Filter("status", "Entry status", FKind::Text, "e.status", &["draft", "posted"]),
            Filter("account_type", "Account type", FKind::Text, "a.account_type", &["asset", "liability", "equity", "income", "expense"]),
            Filter("account_id", "Account", FKind::Uuid, "jl.account_id", &[]),
            Filter("cost_centre_id", "Cost centre", FKind::Uuid, "jl.cost_centre_id", &[]),
            Filter("company_id", "Company", FKind::Uuid, "e.company_id", &[]),
            Filter("currency", "Currency", FKind::Text, "e.currency", &[]),
        ],
    },
    Dataset {
        key: "production_orders",
        label: "Production orders",
        description: "One row per production order.",
        permission: "production_order.read",
        from: concat!(
            "production_orders o",
            joined!("products", "p", "o.tenant_id AND p.id = o.product_id"),
            joined!("warehouses", "w", "o.tenant_id AND w.id = o.warehouse_id"),
            joined!("companies", "c", "o.tenant_id AND c.id = o.company_id")
        ),
        dims: &[
            Dim("status", "Status", "o.status"),
            Dim("product", "Product", "p.name"),
            Dim("warehouse", "Warehouse", "w.name"),
            Dim("due_month", "Due month", "to_char(o.due_date, 'YYYY-MM')"),
            Dim("created_month", "Created month", "to_char(o.created_at AT TIME ZONE 'UTC', 'YYYY-MM')"),
            Dim("company", "Company", "c.name"),
        ],
        measures: &[
            Measure("orders", "Orders", "count", "count(*)"),
            Measure("quantity_planned", "Planned quantity", "quantity", "COALESCE(sum(o.quantity_planned), 0)"),
            Measure("avg_quantity", "Average planned quantity", "quantity", "COALESCE(round(avg(o.quantity_planned), 4), 0)"),
        ],
        filters: &[
            Filter("due_date", "Due date", FKind::Date, "o.due_date", &[]),
            Filter("status", "Status", FKind::Text, "o.status", &["draft", "released", "in_progress", "completed", "cancelled"]),
            Filter("product_id", "Product", FKind::Uuid, "o.product_id", &[]),
            Filter("warehouse_id", "Warehouse", FKind::Uuid, "o.warehouse_id", &[]),
            Filter("company_id", "Company", FKind::Uuid, "o.company_id", &[]),
        ],
    },
];

// ---- Wire types ----

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FilterSpec {
    /// A filter key of the dataset, such as `order_date` or `status`.
    pub key: String,
    /// `eq` or `in` (text and id filters); `eq`, `gte` or `lte` (date filters).
    pub op: String,
    /// One value for `eq`, `gte`, `lte`; any number (up to 50) for `in`. Dates are `YYYY-MM-DD`.
    pub values: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SortSpec {
    /// A dimension or measure key that is also selected.
    pub key: String,
    #[serde(default)]
    pub desc: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ReportRequest {
    pub dataset: String,
    #[serde(default)]
    pub dimensions: Vec<String>,
    pub measures: Vec<String>,
    #[serde(default)]
    pub filters: Vec<FilterSpec>,
    #[serde(default)]
    pub sort: Vec<SortSpec>,
    /// 1-1000, default 200.
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Column {
    pub key: String,
    pub label: String,
    /// `dimension`, `count`, `amount` or `quantity`.
    pub kind: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReportResult {
    pub columns: Vec<Column>,
    /// One array per row, in column order. Every value is text (numbers are exact decimals); null is no value.
    pub rows: Vec<Vec<Option<String>>>,
    /// True when more rows exist than the limit allowed.
    pub truncated: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct KeyLabel {
    pub key: String,
    pub label: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MeasureInfo {
    pub key: String,
    pub label: String,
    pub kind: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct FilterInfo {
    pub key: String,
    pub label: String,
    /// `date`, `text` or `uuid`.
    pub kind: String,
    /// The allowed values, when the filter has a fixed list.
    pub options: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DatasetInfo {
    pub key: String,
    pub label: String,
    pub description: String,
    pub dimensions: Vec<KeyLabel>,
    pub measures: Vec<MeasureInfo>,
    pub filters: Vec<FilterInfo>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ExampleReport {
    pub name: String,
    pub chart_type: String,
    pub definition: ReportRequest,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Catalogue {
    /// Only the datasets the caller may run.
    pub datasets: Vec<DatasetInfo>,
    /// Prebuilt reports over those datasets.
    pub examples: Vec<ExampleReport>,
}

// ---- Catalogue ----

pub fn has_read(perms: &HashSet<String>) -> Result<(), ApiError> {
    if perms.contains("report.read") {
        Ok(())
    } else {
        Err(ApiError::Forbidden)
    }
}

/// The dataset, if it exists and the caller holds its read permission.
fn dataset<'a>(perms: &HashSet<String>, key: &str) -> Result<&'a Dataset, ApiError> {
    let ds = DATASETS
        .iter()
        .find(|d| d.key == key)
        .ok_or_else(|| ApiError::Validation(format!("unknown dataset {key:?}")))?;
    if perms.contains(ds.permission) {
        Ok(ds)
    } else {
        Err(ApiError::Forbidden)
    }
}

fn ex(
    name: &str,
    chart: &str,
    dataset: &str,
    dims: &[&str],
    measures: &[&str],
    filters: Vec<(&str, &str, &[&str])>,
    sort: &[(&str, bool)],
) -> ExampleReport {
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect();
    ExampleReport {
        name: name.into(),
        chart_type: chart.into(),
        definition: ReportRequest {
            dataset: dataset.into(),
            dimensions: s(dims),
            measures: s(measures),
            filters: filters
                .into_iter()
                .map(|(key, op, v)| FilterSpec {
                    key: key.into(),
                    op: op.into(),
                    values: s(v),
                })
                .collect(),
            sort: sort
                .iter()
                .map(|(k, d)| SortSpec {
                    key: k.to_string(),
                    desc: *d,
                })
                .collect(),
            limit: None,
        },
    }
}

pub fn catalogue(perms: &HashSet<String>) -> Result<Catalogue, ApiError> {
    has_read(perms)?;
    let datasets = DATASETS
        .iter()
        .filter(|d| perms.contains(d.permission))
        .map(|d| DatasetInfo {
            key: d.key.into(),
            label: d.label.into(),
            description: d.description.into(),
            dimensions: d
                .dims
                .iter()
                .map(|x| KeyLabel {
                    key: x.0.into(),
                    label: x.1.into(),
                })
                .collect(),
            measures: d
                .measures
                .iter()
                .map(|x| MeasureInfo {
                    key: x.0.into(),
                    label: x.1.into(),
                    kind: x.2.into(),
                })
                .collect(),
            filters: d
                .filters
                .iter()
                .map(|f| FilterInfo {
                    key: f.0.into(),
                    label: f.1.into(),
                    kind: match f.2 {
                        FKind::Date => "date",
                        FKind::Text => "text",
                        FKind::Uuid => "uuid",
                    }
                    .into(),
                    options: f.4.iter().map(|o| o.to_string()).collect(),
                })
                .collect(),
        })
        .collect();
    let examples = vec![
        ex(
            "PO spend by supplier",
            "bar",
            "purchase_orders",
            &["supplier"],
            &["spend", "orders"],
            vec![(
                "status",
                "in",
                &["approved", "partially_received", "received"],
            )],
            &[("spend", true)],
        ),
        ex(
            "PO spend by month",
            "line",
            "purchase_orders",
            &["month"],
            &["spend"],
            vec![(
                "status",
                "in",
                &["approved", "partially_received", "received"],
            )],
            &[("month", false)],
        ),
        ex(
            "Open sales orders by customer",
            "bar",
            "sales_orders",
            &["customer"],
            &["amount", "orders"],
            vec![("status", "in", &["confirmed", "partially_delivered"])],
            &[("amount", true)],
        ),
        ex(
            "Stock movements by warehouse",
            "bar",
            "stock_movements",
            &["warehouse"],
            &["quantity_in", "quantity_out", "net_quantity"],
            vec![],
            &[("net_quantity", true)],
        ),
        ex(
            "Journal lines by account",
            "bar",
            "journal_lines",
            &["account"],
            &["debit", "credit", "net"],
            vec![("status", "eq", &["posted"])],
            &[("account", false)],
        ),
        ex(
            "Receivables aging buckets",
            "donut",
            "customer_invoices",
            &["aging_bucket"],
            &["open"],
            vec![("is_open", "eq", &["true"])],
            &[("aging_bucket", false)],
        ),
        ex(
            "Payables aging buckets",
            "donut",
            "supplier_invoices",
            &["aging_bucket"],
            &["open"],
            vec![("is_open", "eq", &["true"])],
            &[("aging_bucket", false)],
        ),
        ex(
            "Production orders by status",
            "donut",
            "production_orders",
            &["status"],
            &["orders"],
            vec![],
            &[("orders", true)],
        ),
    ]
    .into_iter()
    .filter(|e| dataset(perms, &e.definition.dataset).is_ok())
    .collect();
    Ok(Catalogue { datasets, examples })
}

// ---- Query building and running ----

fn bad(m: String) -> ApiError {
    ApiError::Validation(m)
}

/// Checks a request against the dataset's lists and builds the statement. Used by `run` and by saving (which discards it).
fn build(ds: &Dataset, r: &ReportRequest) -> Result<QueryBuilder<sqlx::Postgres>, ApiError> {
    if r.measures.is_empty() || r.measures.len() > MAX_MEASURES {
        return Err(bad(format!("choose 1 to {MAX_MEASURES} measures")));
    }
    if r.dimensions.len() > MAX_DIMENSIONS {
        return Err(bad(format!("choose at most {MAX_DIMENSIONS} dimensions")));
    }
    if r.filters.len() > MAX_FILTERS {
        return Err(bad(format!("at most {MAX_FILTERS} filters")));
    }
    let uniq = |v: &[String]| v.iter().collect::<HashSet<_>>().len() == v.len();
    if !uniq(&r.dimensions) || !uniq(&r.measures) {
        return Err(bad("a dimension or measure is listed twice".into()));
    }
    let dims: Vec<&Dim> = r
        .dimensions
        .iter()
        .map(|k| {
            ds.dims
                .iter()
                .find(|d| d.0 == k)
                .ok_or_else(|| bad(format!("unknown dimension {k:?}")))
        })
        .collect::<Result<_, _>>()?;
    let measures: Vec<&Measure> = r
        .measures
        .iter()
        .map(|k| {
            ds.measures
                .iter()
                .find(|m| m.0 == k)
                .ok_or_else(|| bad(format!("unknown measure {k:?}")))
        })
        .collect::<Result<_, _>>()?;
    let limit = r.limit.unwrap_or(DEFAULT_LIMIT);
    if !(1..=MAX_LIMIT).contains(&limit) {
        return Err(bad(format!("limit must be 1 to {MAX_LIMIT}")));
    }

    // Aliases d0.., m0.. are made here, never from input.
    let mut q = QueryBuilder::new("SELECT ");
    let aliases: Vec<String> = (0..dims.len())
        .map(|i| format!("q.d{i}::text"))
        .chain((0..measures.len()).map(|i| format!("q.m{i}::text")))
        .collect();
    q.push(aliases.join(", ")).push(" FROM (SELECT ");
    let inner: Vec<String> = dims
        .iter()
        .enumerate()
        .map(|(i, d)| format!("{} AS d{i}", d.2))
        .chain(
            measures
                .iter()
                .enumerate()
                .map(|(i, m)| format!("{} AS m{i}", m.3)),
        )
        .collect();
    q.push(inner.join(", "))
        .push(" FROM ")
        .push(ds.from)
        .push(" WHERE TRUE");

    for f in &r.filters {
        let spec = ds
            .filters
            .iter()
            .find(|x| x.0 == f.key)
            .ok_or_else(|| bad(format!("unknown filter {:?}", f.key)))?;
        if f.values.is_empty()
            || f.values.len() > MAX_VALUES
            || f.values.iter().any(|v| v.len() > 100)
        {
            return Err(bad(format!(
                "filter {} needs 1 to {MAX_VALUES} short values",
                f.key
            )));
        }
        q.push(" AND (").push(spec.3).push(")");
        let one = || {
            if f.values.len() == 1 {
                Ok(&f.values[0])
            } else {
                Err(bad(format!("filter {} {} takes one value", f.key, f.op)))
            }
        };
        match (spec.2, f.op.as_str()) {
            (FKind::Date, op @ ("eq" | "gte" | "lte")) => {
                let d = NaiveDate::parse_from_str(one()?, "%Y-%m-%d")
                    .map_err(|_| bad(format!("filter {} needs a YYYY-MM-DD date", f.key)))?;
                q.push(match op {
                    "eq" => " = ",
                    "gte" => " >= ",
                    _ => " <= ",
                })
                .push_bind(d);
            }
            (FKind::Uuid, "eq" | "in") => {
                let ids = f
                    .values
                    .iter()
                    .map(|v| {
                        Uuid::parse_str(v).map_err(|_| bad(format!("filter {} needs ids", f.key)))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                q.push(" = ANY(").push_bind(ids).push(")");
            }
            (FKind::Text, "eq" | "in") => {
                if let Some(bad_v) = f
                    .values
                    .iter()
                    .find(|v| !spec.4.is_empty() && !spec.4.contains(&v.as_str()))
                {
                    return Err(bad(format!("{bad_v:?} is not a value of filter {}", f.key)));
                }
                if f.op == "eq" {
                    one()?;
                }
                q.push(" = ANY(").push_bind(f.values.clone()).push(")");
            }
            _ => {
                return Err(bad(format!(
                    "operator {:?} does not apply to filter {}",
                    f.op, f.key
                )))
            }
        }
    }
    q.push(" ");
    if !dims.is_empty() {
        q.push("GROUP BY ").push(
            (1..=dims.len())
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(", "),
        );
    }
    q.push(") q ORDER BY ");
    let mut order: Vec<String> = Vec::new();
    for s in &r.sort {
        let col = match (
            r.dimensions.iter().position(|k| *k == s.key),
            r.measures.iter().position(|k| *k == s.key),
        ) {
            (Some(i), _) => format!("q.d{i}"),
            (None, Some(i)) => format!("q.m{i}"),
            _ => {
                return Err(bad(format!(
                    "cannot sort by {:?}: it is not selected",
                    s.key
                )))
            }
        };
        order.push(format!(
            "{col} {} NULLS LAST",
            if s.desc { "DESC" } else { "ASC" }
        ));
    }
    if order.is_empty() {
        order.push("q.m0 DESC".into());
    }
    order.extend((0..dims.len()).map(|i| format!("q.d{i} ASC NULLS LAST")));
    q.push(order.join(", "))
        .push(" LIMIT ")
        .push_bind(limit + 1);
    Ok(q)
}

/// Checks a definition without running it (used when saving). Needs the dataset's permission.
pub fn validate(perms: &HashSet<String>, r: &ReportRequest) -> Result<(), ApiError> {
    build(dataset(perms, &r.dataset)?, r).map(|_| ())
}

/// Runs a report. The caller passes a tenant transaction (`begin_tenant`) and rolls it back afterwards: this sets
/// transaction-local limits (read-only, 8 second timeout).
pub async fn run(
    c: &mut PgConnection,
    perms: &HashSet<String>,
    r: &ReportRequest,
) -> Result<ReportResult, ApiError> {
    has_read(perms)?;
    let ds = dataset(perms, &r.dataset)?;
    let mut q = build(ds, r)?;
    sqlx::query("SET LOCAL transaction_read_only = on")
        .execute(&mut *c)
        .await?;
    sqlx::query("SET LOCAL statement_timeout = '8s'")
        .execute(&mut *c)
        .await?;
    let rows = q.build().fetch_all(&mut *c).await.map_err(|e| {
        match e.as_database_error().and_then(|d| d.code()).as_deref() {
            Some("57014") => {
                bad("the report took too long; add filters or fewer dimensions".into())
            }
            _ => e.into(),
        }
    })?;
    let limit = r.limit.unwrap_or(DEFAULT_LIMIT) as usize;
    let n = r.dimensions.len() + r.measures.len();
    let columns = r
        .dimensions
        .iter()
        .map(|k| {
            ds.dims.iter().find(|d| d.0 == k).map(|d| Column {
                key: d.0.into(),
                label: d.1.into(),
                kind: "dimension".into(),
            })
        })
        .chain(r.measures.iter().map(|k| {
            ds.measures.iter().find(|m| m.0 == k).map(|m| Column {
                key: m.0.into(),
                label: m.1.into(),
                kind: m.2.into(),
            })
        }))
        .flatten()
        .collect();
    let truncated = rows.len() > limit;
    let rows = rows
        .iter()
        .take(limit)
        .map(|row| {
            (0..n)
                .map(|i| row.try_get::<Option<String>, _>(i))
                .collect::<Result<Vec<_>, _>>()
        })
        .collect::<Result<_, _>>()?;
    Ok(ReportResult {
        columns,
        rows,
        truncated,
    })
}
