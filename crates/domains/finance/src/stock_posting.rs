//! Posting engine for stock (ADR 0018): per-company rules map a stock event to a debit and a credit account, and the
//! engine turns the value already stored on the stock movements into a posted journal entry in the same transaction.
//! Opt-in: without a rule for the event nothing is posted and stock behaves as before. Accepted without an accounting
//! review and with no compliance claim for any country's rules.
use crate::journal::{self, EntryInput, LineInput};
use crate::{ap, bad};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::{NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

/// Event kinds a rule can be set for. `goods_issue_production` is reserved: no flow uses it yet (ADR 0018).
pub const KINDS: [&str; 5] = [
    "goods_receipt",
    "goods_issue_sale",
    "goods_issue_production",
    "production_receipt",
    "stock_adjustment",
];

// ---- Rules ----

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct PostingRule {
    pub company_id: Uuid,
    /// goods_receipt, goods_issue_sale, goods_issue_production (reserved), production_receipt or stock_adjustment.
    pub event_kind: String,
    pub debit_account_id: Uuid,
    pub debit_account_code: String,
    pub credit_account_id: Uuid,
    pub credit_account_code: String,
    /// The ledger currency of generated entries. Stock costs are taken to be in it; nothing is converted.
    pub currency: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RuleInput {
    pub event_kind: String,
    pub debit_account_id: Uuid,
    pub credit_account_id: Uuid,
}

/// The complete set of rules of one company. Kinds left out are removed, which turns posting off for them.
#[derive(Debug, Deserialize, ToSchema)]
pub struct RulesInput {
    pub company_id: Uuid,
    /// Three capital letters, e.g. `EUR`.
    pub currency: String,
    pub rules: Vec<RuleInput>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DefaultRule {
    pub event_kind: String,
    /// Empty when the starter-chart account is missing; the user picks one.
    pub debit_account_id: Option<Uuid>,
    pub credit_account_id: Option<Uuid>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RuleDefaults {
    pub company_id: Uuid,
    pub currency: String,
    pub rules: Vec<DefaultRule>,
}

pub async fn list_rules(
    c: &mut PgConnection,
    company_id: Uuid,
) -> Result<Vec<PostingRule>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT r.company_id, r.event_kind, r.debit_account_id, d.code AS debit_account_code,
                r.credit_account_id, k.code AS credit_account_code, r.currency
           FROM posting_rules r
           JOIN accounts d ON d.tenant_id = r.tenant_id AND d.id = r.debit_account_id
           JOIN accounts k ON k.tenant_id = r.tenant_id AND k.id = r.credit_account_id
          WHERE r.company_id = $1 ORDER BY r.event_kind",
    )
    .bind(company_id)
    .fetch_all(c)
    .await?)
}

/// Suggestions from the starter chart: 1300 Inventory, 5100 Cost of goods, and the GRNI account from the finance account
/// settings. Nothing is saved.
pub async fn defaults(c: &mut PgConnection, company_id: Uuid) -> Result<RuleDefaults, ApiError> {
    let known: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM companies WHERE id = $1)")
        .bind(company_id)
        .fetch_one(&mut *c)
        .await?;
    if !known {
        return Err(ApiError::NotFound("company"));
    }
    let by_code = |code: &'static str| {
        sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM accounts WHERE company_id = $1 AND code = $2 AND postable AND active",
        )
        .bind(company_id)
        .bind(code)
    };
    let inventory = by_code("1300").fetch_optional(&mut *c).await?;
    let cogs = by_code("5100").fetch_optional(&mut *c).await?;
    let grni = ap::get_account_settings(c, company_id)
        .await?
        .grni_account_id;
    // Stock entries are in the company's base currency (ADR 0030); the currency stored on a rule is no longer used for new entries.
    let currency = atlas_currency::base_currency(c, company_id).await?;
    let rule = |kind: &str, d: Option<Uuid>, k: Option<Uuid>| DefaultRule {
        event_kind: kind.into(),
        debit_account_id: d,
        credit_account_id: k,
    };
    Ok(RuleDefaults {
        company_id,
        currency,
        rules: vec![
            rule("goods_receipt", inventory, grni),
            rule("goods_issue_sale", cogs, inventory),
            rule("production_receipt", inventory, inventory),
            rule("stock_adjustment", inventory, cogs),
        ],
    })
}

/// Replaces the company's rules. Accounts must belong to the company, be active and postable, and not require a cost centre
/// (a generated entry carries none). The goods-receipt credit must be the GRNI account of the finance account settings once
/// that is set, so the supplier-invoice posting clears what the receipt credited (ADR 0015).
pub async fn put_rules(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: RulesInput,
) -> Result<Vec<PostingRule>, ApiError> {
    let currency = input.currency.trim();
    if currency.len() != 3 || !currency.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(bad("currency must be three capital letters"));
    }
    let known: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM companies WHERE id = $1)")
        .bind(input.company_id)
        .fetch_one(&mut *c)
        .await?;
    if !known {
        return Err(bad("company does not exist"));
    }
    let grni = ap::get_account_settings(c, input.company_id)
        .await?
        .grni_account_id;
    let mut seen = std::collections::HashSet::new();
    for r in &input.rules {
        if !KINDS.contains(&r.event_kind.as_str()) {
            return Err(bad(format!("unknown event kind {}", r.event_kind)));
        }
        if !seen.insert(r.event_kind.as_str()) {
            return Err(bad(format!("{} is given twice", r.event_kind)));
        }
        for id in [r.debit_account_id, r.credit_account_id] {
            let a: Option<(Uuid, bool, bool, bool)> = sqlx::query_as(
                "SELECT company_id, postable, active, requires_cost_centre FROM accounts WHERE id = $1",
            )
            .bind(id)
            .fetch_optional(&mut *c)
            .await?;
            match a {
                None => return Err(bad("an account does not exist")),
                Some((co, ..)) if co != input.company_id => {
                    return Err(bad("an account belongs to another company"))
                }
                Some((_, postable, active, _)) if !postable || !active => {
                    return Err(bad("accounts must be active and postable"))
                }
                Some((.., true)) => return Err(bad(
                    "an account that requires a cost centre cannot be used in a generated entry",
                )),
                Some(_) => {}
            }
        }
        if r.event_kind == "goods_receipt" && grni.is_some_and(|g| g != r.credit_account_id) {
            return Err(ApiError::Conflict(
                "the goods receipt rule must credit the goods-received-not-invoiced account of the finance account settings".into(),
            ));
        }
    }
    let kinds: Vec<&str> = input.rules.iter().map(|r| r.event_kind.as_str()).collect();
    sqlx::query("DELETE FROM posting_rules WHERE company_id = $1 AND NOT (event_kind = ANY($2))")
        .bind(input.company_id)
        .bind(&kinds)
        .execute(&mut *c)
        .await?;
    for r in &input.rules {
        sqlx::query(
            "INSERT INTO posting_rules (tenant_id, company_id, event_kind, debit_account_id, credit_account_id, currency, updated_by)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6)
             ON CONFLICT (tenant_id, company_id, event_kind) DO UPDATE SET debit_account_id = $3, credit_account_id = $4,
               currency = $5, updated_by = $6, updated_at = now()",
        )
        .bind(input.company_id)
        .bind(&r.event_kind)
        .bind(r.debit_account_id)
        .bind(r.credit_account_id)
        .bind(currency)
        .bind(actor.user_id)
        .execute(&mut *c)
        .await?;
    }
    actor
        .record(
            c,
            "posting_rules.updated",
            "company",
            input.company_id,
            json!({ "kinds": kinds, "currency": currency }),
        )
        .await?;
    list_rules(c, input.company_id).await
}

// ---- The engine ----

/// A stock document that may produce a journal entry. The id is the document's (the completion's for both completion events).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    GoodsReceipt,
    GoodsReceiptReversal,
    Delivery,
    DeliveryReversal,
    Completion,
    CompletionReversal,
    CountAdjustment,
}

struct Plan {
    rule_kind: &'static str,
    /// Document type of the link, and of the movements except for a completion reversal.
    link_type: &'static str,
    movement_source: &'static str,
    movement_type: &'static str,
    reversal: bool,
    /// Value on the movements is negative for outgoing stock; the entry is the other way round.
    negate: bool,
    label: &'static str,
}

fn plan(e: Event) -> Plan {
    let p = |rule_kind, link_type, movement_source, movement_type, reversal, negate, label| Plan {
        rule_kind,
        link_type,
        movement_source,
        movement_type,
        reversal,
        negate,
        label,
    };
    match e {
        Event::GoodsReceipt => p(
            "goods_receipt",
            "goods_receipt",
            "goods_receipt",
            "receipt",
            false,
            false,
            "Goods receipt",
        ),
        Event::GoodsReceiptReversal => p(
            "goods_receipt",
            "goods_receipt",
            "goods_receipt",
            "reversal",
            true,
            true,
            "Goods receipt reversal",
        ),
        Event::Delivery => p(
            "goods_issue_sale",
            "delivery",
            "delivery",
            "issue",
            false,
            true,
            "Delivery",
        ),
        Event::DeliveryReversal => p(
            "goods_issue_sale",
            "delivery",
            "delivery",
            "reversal",
            true,
            false,
            "Delivery reversal",
        ),
        Event::Completion => p(
            "production_receipt",
            "production_completion",
            "production_completion",
            "receipt",
            false,
            false,
            "Production completion",
        ),
        Event::CompletionReversal => p(
            "production_receipt",
            "production_completion",
            "production_completion_reversal",
            "reversal",
            true,
            false,
            "Production completion reversal",
        ),
        Event::CountAdjustment => p(
            "stock_adjustment",
            "stock_count",
            "stock_count",
            "adjustment",
            false,
            false,
            "Stock count adjustment",
        ),
    }
}

/// Posts the journal entry for a stock document, in the caller's transaction and after its stock movements. Returns the entry,
/// or `None` when there is nothing to post: no rule for the event (posting is opt-in), a zero value, or a reversal whose
/// original was never posted. Repeating the call for the same document returns the existing entry and writes nothing.
/// The entry is written and posted by the acting user and flagged `system_generated` (ADR 0018).
pub async fn post_event(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    event: Event,
    document_id: Uuid,
) -> Result<Option<Uuid>, ApiError> {
    let pl = plan(event);
    let direction = if pl.reversal { "reversal" } else { "posting" };
    let existing: Option<Uuid> = sqlx::query_scalar(
        "SELECT journal_entry_id FROM stock_journal_links WHERE source_type = $1 AND source_id = $2 AND direction = $3",
    )
    .bind(pl.link_type)
    .bind(document_id)
    .bind(direction)
    .fetch_optional(&mut *c)
    .await?;
    if existing.is_some() {
        return Ok(existing);
    }
    // Movements of a completion reversal hang off the reversal record, not the completion.
    let movement_id = if event == Event::CompletionReversal {
        match sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM production_completion_reversals WHERE completion_id = $1",
        )
        .bind(document_id)
        .fetch_optional(&mut *c)
        .await?
        {
            Some(id) => id,
            None => return Ok(None),
        }
    } else {
        document_id
    };
    // Completion reversal: only the restored components count (the finished product leaves with an equal value).
    let sql = if event == Event::CompletionReversal {
        "SELECT company_id, COALESCE(sum(value) FILTER (WHERE value > 0), 0), max((created_at AT TIME ZONE 'UTC')::date) FROM stock_movements
          WHERE source_type = $1 AND source_id = $2 AND movement_type = $3 GROUP BY company_id"
    } else {
        "SELECT company_id, COALESCE(sum(value), 0), max((created_at AT TIME ZONE 'UTC')::date) FROM stock_movements
          WHERE source_type = $1 AND source_id = $2 AND movement_type = $3 GROUP BY company_id"
    };
    let found: Option<(Uuid, Decimal, Option<NaiveDate>)> = sqlx::query_as(sql)
        .bind(pl.movement_source)
        .bind(movement_id)
        .bind(pl.movement_type)
        .fetch_optional(&mut *c)
        .await?;
    let Some((company, mut amount, moved_on)) = found else {
        return Ok(None);
    };
    // The entry is dated the day the stock moved: today for a live document, an earlier day for a back-dated one (ADR 0038).
    let entry_date = moved_on.unwrap_or_else(|| Utc::now().date_naive());
    if pl.negate {
        amount = -amount;
    }
    let rule: Option<(Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT debit_account_id, credit_account_id, currency FROM posting_rules WHERE company_id = $1 AND event_kind = $2",
    )
    .bind(company)
    .bind(pl.rule_kind)
    .fetch_optional(&mut *c)
    .await?;
    // A reversal is the mirror of the original entry, whatever the rules say now. Without an original (posting was off then)
    // there is nothing to undo.
    let mut reverses = None;
    let (debit, credit, currency) = if pl.reversal {
        let original: Option<Uuid> = sqlx::query_scalar(
            "SELECT journal_entry_id FROM stock_journal_links WHERE source_type = $1 AND source_id = $2 AND direction = 'posting'",
        )
        .bind(pl.link_type)
        .bind(document_id)
        .fetch_optional(&mut *c)
        .await?;
        let Some(original) = original else {
            return Ok(None);
        };
        let orig = journal::get(c, original).await?;
        let (Some(d), Some(k)) = (
            orig.lines.iter().find(|l| l.debit > Decimal::ZERO),
            orig.lines.iter().find(|l| l.credit > Decimal::ZERO),
        ) else {
            return Ok(None);
        };
        amount = amount.abs();
        if orig.header.total == amount {
            reverses = Some(original);
        }
        // Swapped: what the original debited is credited.
        (k.account_id, d.account_id, orig.header.currency.clone())
    } else {
        let Some((d, k, _)) = rule else {
            return Ok(None);
        };
        let cur = atlas_currency::base_currency(c, company).await?;
        // A count loss runs the other way round.
        if amount.is_sign_negative() {
            amount = -amount;
            (k, d, cur)
        } else {
            (d, k, cur)
        }
    };
    if amount.is_zero() {
        return Ok(None);
    }
    let number: Option<String> = match pl.link_type {
        "goods_receipt" => {
            sqlx::query_scalar("SELECT number FROM goods_receipts WHERE id = $1")
                .bind(document_id)
                .fetch_optional(&mut *c)
                .await?
        }
        "delivery" => {
            sqlx::query_scalar("SELECT number FROM deliveries WHERE id = $1")
                .bind(document_id)
                .fetch_optional(&mut *c)
                .await?
        }
        "stock_count" => {
            sqlx::query_scalar("SELECT number FROM stock_counts WHERE id = $1")
                .bind(document_id)
                .fetch_optional(&mut *c)
                .await?
        }
        _ => None,
    };
    let memo = match &number {
        Some(n) => format!("{} {n}", pl.label),
        None => pl.label.to_string(),
    };
    let entry = EntryInput {
        company_id: company,
        entry_date,
        currency,
        memo: Some(memo),
        lines: vec![
            LineInput {
                account_id: debit,
                debit: amount,
                credit: Decimal::ZERO,
                description: Some(pl.label.into()),
                cost_centre_id: None,
            },
            LineInput {
                account_id: credit,
                debit: Decimal::ZERO,
                credit: amount,
                description: Some(pl.label.into()),
                cost_centre_id: None,
            },
        ],
    };
    let je = journal::insert_entry_with(c, actor, &entry, reverses, actor.user_id, true).await?;
    journal::post(c, actor, je).await?;
    sqlx::query(
        "INSERT INTO stock_journal_links (tenant_id, company_id, journal_entry_id, event_kind, source_type, source_id, direction)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6)",
    )
    .bind(company)
    .bind(je)
    .bind(pl.rule_kind)
    .bind(pl.link_type)
    .bind(document_id)
    .bind(direction)
    .execute(&mut *c)
    .await?;
    actor
        .record(
            c,
            "stock_posting.posted",
            "journal_entry",
            je,
            json!({ "event": pl.rule_kind, "source_type": pl.link_type, "source_id": document_id, "direction": direction, "amount": amount.to_string() }),
        )
        .await?;
    Ok(Some(je))
}

// ---- Links (EC7) ----

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct DocumentJournal {
    pub journal_entry_id: Uuid,
    pub number: String,
    pub entry_date: NaiveDate,
    /// posting or reversal.
    pub direction: String,
    pub event_kind: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub total: Decimal,
}

/// The journal entries a stock document produced (its posting, then its reversal).
pub async fn document_journals(
    c: &mut PgConnection,
    source_type: &str,
    source_id: Uuid,
) -> Result<Vec<DocumentJournal>, ApiError> {
    if ![
        "goods_receipt",
        "delivery",
        "production_completion",
        "stock_count",
    ]
    .contains(&source_type)
    {
        return Err(bad("unknown document type"));
    }
    Ok(sqlx::query_as(
        "SELECT l.journal_entry_id, e.number, e.entry_date, l.direction, l.event_kind,
                (SELECT COALESCE(sum(j.debit), 0) FROM journal_lines j WHERE j.tenant_id = e.tenant_id AND j.entry_id = e.id) AS total
           FROM stock_journal_links l JOIN journal_entries e ON e.tenant_id = l.tenant_id AND e.id = l.journal_entry_id
          WHERE l.source_type = $1 AND l.source_id = $2 ORDER BY l.created_at, l.direction DESC",
    )
    .bind(source_type)
    .bind(source_id)
    .fetch_all(c)
    .await?)
}

// ---- Stock valuation report ----

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ValuationRow {
    pub company_id: Uuid,
    pub company_name: String,
    pub warehouse_id: Uuid,
    pub warehouse_code: String,
    pub product_id: Uuid,
    pub sku: String,
    pub product_name: String,
    pub unit_code: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub quantity: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub value: Decimal,
    /// Value divided by quantity; 0 when there is no stock.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub average_cost: Decimal,
}

/// Stock value of a company against the ledger balance of the inventory account named by its goods-receipt rule.
#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Reconciliation {
    pub company_id: Uuid,
    pub company_name: String,
    pub account_id: Uuid,
    pub account_code: String,
    pub account_name: String,
    /// Debits less credits of posted entries on the account.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub ledger_balance: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub stock_value: Decimal,
    /// Ledger less stock. Not zero when stock predates posting, opening stock was imported, or the account is shared.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub difference: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ValuationReport {
    pub rows: Vec<ValuationRow>,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub total_value: Decimal,
    pub reconciliation: Vec<Reconciliation>,
}

#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ValuationParams {
    pub company_id: Option<Uuid>,
    pub warehouse_id: Option<Uuid>,
}

// shortcut: no paging, every balance with stock or value is returned; add paging when a tenant has thousands of pairs.
pub async fn valuation_report(
    c: &mut PgConnection,
    p: &ValuationParams,
) -> Result<ValuationReport, ApiError> {
    let rows: Vec<ValuationRow> = sqlx::query_as(
        "SELECT b.company_id, co.name AS company_name, b.warehouse_id, w.code AS warehouse_code, b.product_id, pr.sku,
                pr.name AS product_name, u.code AS unit_code, b.quantity, b.value,
                CASE WHEN b.quantity > 0 THEN round(b.value / b.quantity, 4) ELSE 0 END AS average_cost
           FROM stock_balances b
           JOIN companies co ON co.tenant_id = b.tenant_id AND co.id = b.company_id
           JOIN warehouses w ON w.tenant_id = b.tenant_id AND w.id = b.warehouse_id
           JOIN products pr ON pr.tenant_id = b.tenant_id AND pr.id = b.product_id
           JOIN units_of_measure u ON u.tenant_id = pr.tenant_id AND u.id = pr.uom_id
          WHERE ($1::uuid IS NULL OR b.company_id = $1) AND ($2::uuid IS NULL OR b.warehouse_id = $2)
            AND (b.quantity > 0 OR b.value <> 0)
          ORDER BY co.name, w.code, pr.sku",
    )
    .bind(p.company_id)
    .bind(p.warehouse_id)
    .fetch_all(&mut *c)
    .await?;
    let total_value = rows.iter().map(|r| r.value).sum();
    let reconciliation = sqlx::query_as(
        "SELECT r.company_id, co.name AS company_name, a.id AS account_id, a.code AS account_code, a.name AS account_name,
                COALESCE((SELECT sum(l.debit) - sum(l.credit) FROM journal_lines l
                           JOIN journal_entries e ON e.tenant_id = l.tenant_id AND e.id = l.entry_id AND e.status = 'posted'
                          WHERE l.tenant_id = r.tenant_id AND l.account_id = a.id), 0) AS ledger_balance,
                COALESCE((SELECT sum(b.value) FROM stock_balances b WHERE b.tenant_id = r.tenant_id AND b.company_id = r.company_id), 0) AS stock_value,
                COALESCE((SELECT sum(l.debit) - sum(l.credit) FROM journal_lines l
                           JOIN journal_entries e ON e.tenant_id = l.tenant_id AND e.id = l.entry_id AND e.status = 'posted'
                          WHERE l.tenant_id = r.tenant_id AND l.account_id = a.id), 0)
                - COALESCE((SELECT sum(b.value) FROM stock_balances b WHERE b.tenant_id = r.tenant_id AND b.company_id = r.company_id), 0) AS difference
           FROM posting_rules r
           JOIN companies co ON co.tenant_id = r.tenant_id AND co.id = r.company_id
           JOIN accounts a ON a.tenant_id = r.tenant_id AND a.id = r.debit_account_id
          WHERE r.event_kind = 'goods_receipt' AND ($1::uuid IS NULL OR r.company_id = $1)
          ORDER BY co.name",
    )
    .bind(p.company_id)
    .fetch_all(c)
    .await?;
    Ok(ValuationReport {
        rows,
        total_value,
        reconciliation,
    })
}
