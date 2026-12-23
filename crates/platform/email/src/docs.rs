//! The documents that can be e-mailed and the plain-text summary that is sent for them. Built here from the database, never
//! taken from the caller, so the mail says what Atlas holds. The same data feeds the PDF attachment (ADR 0041).
use atlas_errors::ApiError;
use sqlx::PgConnection;
use uuid::Uuid;

pub struct Spec {
    pub kind: &'static str,
    pub label: &'static str,
    /// The permission that lets someone see the document: needed besides `email.send`.
    pub read: &'static str,
    /// The `email_messages` column that references it.
    pub column: &'static str,
    pub partner: &'static str,
    head: &'static str,
    lines: &'static str,
}

macro_rules! head {
    ($t:literal, $date:literal, $pt:literal, $pc:literal, $amounts:expr) => {
        concat!(
            "SELECT d.number, d.",
            $date,
            "::text, p.name, p.email, d.currency, d.status, ",
            $amounts,
            " FROM ",
            $t,
            " d JOIN ",
            $pt,
            " p ON p.tenant_id = d.tenant_id AND p.id = d.",
            $pc,
            " WHERE d.id = $1"
        )
    };
}
macro_rules! lines {
    ($t:literal, $fk:literal, $uom:literal) => {
        concat!(
            "SELECT l.line_no, pr.sku, pr.name, trim_scale(l.quantity)::text, trim_scale(l.unit_price)::text, l.line_total::text, u.code
               FROM ", $t, " l JOIN products pr ON pr.tenant_id = l.tenant_id AND pr.id = l.product_id
               JOIN units_of_measure u ON u.tenant_id = l.tenant_id AND u.id = ", $uom, "
              WHERE l.", $fk, " = $1 ORDER BY l.line_no LIMIT 2001"
        )
    };
}
/// Subtotal, tax and total as the purchase order's print sheet shows them.
macro_rules! po_amounts {
    () => {
        "(SELECT COALESCE(sum(line_total), 0)::text FROM purchase_order_lines l WHERE l.purchase_order_id = d.id),
         (SELECT COALESCE(sum(tax_amount), 0)::text FROM purchase_order_lines l WHERE l.purchase_order_id = d.id),
         (SELECT (COALESCE(sum(line_total), 0) + COALESCE(sum(tax_amount), 0))::text FROM purchase_order_lines l WHERE l.purchase_order_id = d.id)"
    };
}
macro_rules! net {
    ($t:literal, $fk:literal) => {
        concat!(
            "(SELECT COALESCE(sum(line_total), 0)::text FROM ",
            $t,
            " l WHERE l.",
            $fk,
            " = d.id), NULL::text, NULL::text"
        )
    };
}

pub const SPECS: [Spec; 5] = [
    Spec {
        kind: "purchase_order",
        label: "Purchase order",
        read: "purchase_order.read",
        column: "purchase_order_id",
        partner: "Supplier",
        head: head!(
            "purchase_orders",
            "order_date",
            "suppliers",
            "supplier_id",
            po_amounts!()
        ),
        lines: lines!("purchase_order_lines", "purchase_order_id", "l.uom_id"),
    },
    Spec {
        kind: "quotation",
        label: "Quotation",
        read: "quotation.read",
        column: "quotation_id",
        partner: "Customer",
        head: head!(
            "quotations",
            "quote_date",
            "customers",
            "customer_id",
            net!("quotation_lines", "quotation_id")
        ),
        lines: lines!("quotation_lines", "quotation_id", "pr.uom_id"),
    },
    Spec {
        kind: "sales_order",
        label: "Sales order",
        read: "sales_order.read",
        column: "sales_order_id",
        partner: "Customer",
        head: head!(
            "sales_orders",
            "order_date",
            "customers",
            "customer_id",
            net!("sales_order_lines", "sales_order_id")
        ),
        lines: lines!("sales_order_lines", "sales_order_id", "pr.uom_id"),
    },
    Spec {
        kind: "customer_invoice",
        label: "Invoice",
        read: "customer_invoice.read",
        column: "customer_invoice_id",
        partner: "Customer",
        head: head!(
            "customer_invoices",
            "invoice_date",
            "customers",
            "customer_id",
            "d.subtotal::text, d.tax_total::text, d.total::text"
        ),
        lines: lines!("customer_invoice_lines", "invoice_id", "pr.uom_id"),
    },
    // Not a row of its own: built from a statement the HTTP layer computed (`StatementData`), so `head` and `lines` are unused.
    Spec {
        kind: "supplier_statement",
        label: "Supplier statement",
        read: "finance.read",
        column: "supplier_id",
        partner: "Supplier",
        head: "",
        lines: "",
    },
];

/// One line of a supplier statement, already formatted.
pub struct StatementLine {
    pub date: String,
    pub kind: String,
    pub number: String,
    pub reference: Option<String>,
    pub amount: String,
    pub balance: String,
}

/// A supplier's statement as the finance crate computed it. The HTTP layer converts it: this crate reads no finance tables.
pub struct StatementData {
    pub currency: String,
    pub from: String,
    pub to: String,
    pub opening: String,
    pub closing: String,
    pub lines: Vec<StatementLine>,
}

pub fn spec(kind: &str) -> Result<&'static Spec, ApiError> {
    SPECS
        .iter()
        .find(|s| s.kind == kind)
        .ok_or_else(|| ApiError::Validation("this document type cannot be e-mailed".into()))
}

/// A document ready to be mailed.
pub struct Doc {
    pub spec: &'static Spec,
    pub number: String,
    pub partner_name: String,
    /// The partner's e-mail on file: only a suggestion for the To field.
    pub partner_email: Option<String>,
    /// The facts and lines as plain text.
    pub summary: String,
    pub date: String,
    pub status: String,
    pub currency: String,
    /// The subtotal (or, for quotations and sales orders, the total).
    pub net: String,
    pub tax: Option<String>,
    pub total: Option<String>,
    /// Every line (up to 2000; `too_many_lines` says more exist), unlike the summary which stops at 100.
    pub lines: Vec<DocLine>,
    pub too_many_lines: bool,
}

pub struct DocLine {
    pub sku: String,
    pub name: String,
    pub qty: String,
    pub unit: String,
    pub price: String,
    pub amount: String,
}

type Head = (
    String,
    String,
    String,
    Option<String>,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
);
type Line = (i32, String, String, String, String, String, String);

/// A supplier statement as a document: its lines print as `date | document | | | amount | balance`.
async fn statement_doc(
    c: &mut PgConnection,
    spec: &'static Spec,
    id: Uuid,
    st: Option<&StatementData>,
) -> Result<Doc, ApiError> {
    let st = st.ok_or_else(|| {
        ApiError::Validation("give the statement's company, currency and period".into())
    })?;
    let (name, email): (String, Option<String>) =
        sqlx::query_as("SELECT name, email FROM suppliers WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *c)
            .await?
            .ok_or(ApiError::NotFound("supplier"))?;
    // Free text from the caller ends up in the document number (60 characters at most), so only a real currency code passes.
    let currency = st.currency.to_ascii_uppercase();
    if currency.len() != 3 || !currency.chars().all(|c| c.is_ascii_uppercase()) {
        return Err(ApiError::Validation(
            "currency must be 3 letters, for example INR".into(),
        ));
    }
    let number = format!("{currency} {} to {}", st.from, st.to);
    let all: Vec<DocLine> = st
        .lines
        .iter()
        .take(2000)
        .map(|l| DocLine {
            sku: l.date.clone(),
            name: match &l.reference {
                Some(r) if !r.is_empty() => format!("{} {} ({r})", l.kind, l.number),
                _ => format!("{} {}", l.kind, l.number),
            },
            qty: String::new(),
            unit: String::new(),
            price: l.amount.clone(),
            amount: l.balance.clone(),
        })
        .collect();
    let mut s = format!(
        "{} {number}\nSupplier: {name}\nCurrency: {currency}\nOpening balance: {}\n\n",
        spec.label, st.opening
    );
    for l in all.iter().take(100) {
        s += &format!("{} {}: {} (owed {})\n", l.sku, l.name, l.price, l.amount);
    }
    if all.len() > 100 {
        s += "(only the first 100 lines are shown)\n";
    }
    s += &format!("\nClosing balance: {} {currency}\n", st.closing);
    Ok(Doc {
        spec,
        number,
        partner_name: name,
        partner_email: email,
        summary: s,
        date: st.to.clone(),
        status: format!("{} to {}", st.from, st.to),
        currency,
        net: st.opening.clone(),
        tax: None,
        total: Some(st.closing.clone()),
        too_many_lines: st.lines.len() > 2000,
        lines: all,
    })
}

pub async fn load(
    c: &mut PgConnection,
    kind: &str,
    id: Uuid,
    st: Option<&StatementData>,
) -> Result<Doc, ApiError> {
    let spec = spec(kind)?;
    if kind == "supplier_statement" {
        return statement_doc(c, spec, id, st).await;
    }
    let h: Head = sqlx::query_as(spec.head)
        .bind(id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(ApiError::NotFound("document"))?;
    let (number, date, partner_name, partner_email, currency, status, net, tax, total) = h;
    let mut lines: Vec<Line> = sqlx::query_as(spec.lines)
        .bind(id)
        .fetch_all(&mut *c)
        .await?;
    let too_many_lines = lines.len() > 2000;
    lines.truncate(2000);
    let more = lines.len() > 100;
    let all: Vec<DocLine> = lines
        .iter()
        .map(|(_, sku, name, qty, price, amount, unit)| DocLine {
            sku: sku.clone(),
            name: name.clone(),
            qty: qty.clone(),
            unit: unit.clone(),
            price: price.clone(),
            amount: amount.clone(),
        })
        .collect();
    lines.truncate(100);
    let mut s = format!(
        "{} {number}\nDate: {date}\nStatus: {status}\n{}: {partner_name}\nCurrency: {currency}\n\n",
        spec.label, spec.partner
    );
    for (no, sku, name, qty, price, amount, _) in lines {
        s += &format!("{no}. {sku} {name}: {qty} x {price} = {amount}\n");
    }
    if more {
        s += "(only the first 100 lines are shown)\n";
    }
    s += &format!(
        "\n{}: {net} {currency}\n",
        if total.is_some() { "Subtotal" } else { "Total" }
    );
    if let Some(t) = &tax {
        s += &format!("Tax: {t} {currency}\n");
    }
    if let Some(t) = &total {
        s += &format!("Total: {t} {currency}\n");
    }
    Ok(Doc {
        spec,
        number,
        partner_name,
        partner_email,
        summary: s,
        date,
        status,
        currency,
        net,
        tax,
        total,
        lines: all,
        too_many_lines,
    })
}
