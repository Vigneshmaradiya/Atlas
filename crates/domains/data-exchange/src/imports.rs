//! Import kinds beyond master data (ADR 0040). Each is an [`Importer`] for the engine in `atlas_master_data::imports`,
//! so validate, all-or-nothing commit, history and the audit entry are shared. Rows go through the same domain
//! functions as hand entry: `create_account`, `create_cost_centre`, `inventory::post_with`, `create_bom`,
//! `journal::create`.
use atlas_audit::Actor;
use atlas_controlling::{create_cost_centre, CostCentreInput};
use atlas_errors::ApiError;
use atlas_finance::journal::{self, EntryInput, LineInput};
use atlas_finance::{create_account, AccountInput};
use atlas_inventory::{post_with, Posting};
use atlas_manufacturing::{create_bom, BomInput, BomLineInput};
use atlas_master_data::custom_fields::FieldDef;
use atlas_master_data::imports::{bad, cell, Entity, Importer, Row};
use chrono::{NaiveDate, TimeZone, Utc};
use rust_decimal::Decimal;
use serde_json::{json, Value};
use sqlx::PgConnection;
use std::str::FromStr;
use uuid::Uuid;

/// Memo that marks the journal this import writes, so a second import is a conflict (unless it was reversed).
const OPENING_MEMO: &str = "Opening balances";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Core(Entity),
    Accounts,
    CostCentres,
    OpeningStock,
    Boms,
    OpeningBalances,
}

impl Kind {
    pub fn parse(s: &str) -> Result<Self, ApiError> {
        Ok(match s {
            "accounts" => Self::Accounts,
            "cost-centres" => Self::CostCentres,
            "opening-stock" => Self::OpeningStock,
            "boms" => Self::Boms,
            "opening-balances" => Self::OpeningBalances,
            _ => Self::Core(Entity::parse(s)?),
        })
    }
}

fn up(row: &Row, k: &str) -> String {
    cell(row, k).unwrap_or("").to_uppercase()
}

fn dec(row: &Row, k: &str) -> Result<Option<Decimal>, ApiError> {
    cell(row, k)
        .map(|v| Decimal::from_str(v).map_err(|_| bad(format!("{k} must be a number"))))
        .transpose()
}

fn flag(row: &Row, k: &str, default: bool) -> Result<bool, ApiError> {
    Ok(match cell(row, k).map(str::to_lowercase).as_deref() {
        None => default,
        Some("true" | "yes" | "1") => true,
        Some("false" | "no" | "0") => false,
        Some(_) => return Err(bad(format!("{k} must be true or false"))),
    })
}

fn date(row: &Row, k: &str) -> Result<NaiveDate, ApiError> {
    let v = cell(row, k).ok_or_else(|| bad(format!("{k} is required")))?;
    NaiveDate::parse_from_str(v, "%Y-%m-%d")
        .map_err(|_| bad(format!("{k} must be a date like 2026-04-01")))
}

/// The company a row belongs to: its `company` column (the company name), or the only company when there is just one.
async fn company(c: &mut PgConnection, row: &Row) -> Result<Uuid, ApiError> {
    match cell(row, "company") {
        Some(n) => sqlx::query_scalar("SELECT id FROM companies WHERE lower(name) = lower($1)")
            .bind(n)
            .fetch_optional(c)
            .await?
            .ok_or_else(|| bad(format!("unknown company '{n}'"))),
        None => {
            let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM companies LIMIT 2")
                .fetch_all(c)
                .await?;
            match ids.as_slice() {
                [one] => Ok(*one),
                [] => Err(bad("there is no company yet")),
                _ => Err(bad("company is required when there are several companies")),
            }
        }
    }
}

async fn lookup(
    c: &mut PgConnection,
    sql: &'static str,
    company: Uuid,
    code: &str,
    what: &str,
) -> Result<Uuid, ApiError> {
    sqlx::query_scalar(sql)
        .bind(company)
        .bind(code)
        .fetch_optional(c)
        .await?
        .ok_or_else(|| bad(format!("unknown {what} '{code}'")))
}

const ACCOUNT_BY_CODE: &str = "SELECT id FROM accounts WHERE company_id = $1 AND code = $2";
const CC_BY_CODE: &str = "SELECT id FROM cost_centres WHERE company_id = $1 AND code = $2";

async fn by_sku(c: &mut PgConnection, sku: &str, what: &str) -> Result<Uuid, ApiError> {
    sqlx::query_scalar("SELECT id FROM products WHERE sku = $1")
        .bind(sku.to_uppercase())
        .fetch_optional(c)
        .await?
        .ok_or_else(|| bad(format!("unknown {what} '{sku}'")))
}

/// Rows that belong to one record (a BOM's components, a journal's lines) become one unit whose `lines` is a JSON array
/// of `{row, ...columns}`, so the engine still runs one savepoint per record and issues name the source row.
fn merge(rows: &[Row], group_by: impl Fn(&Row) -> String, head: &[&str]) -> Vec<(usize, Row)> {
    let mut out: Vec<(usize, Row, Vec<Value>)> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let k = group_by(r);
        let at = out.iter().position(|(_, h, _)| h.get("\0key") == Some(&k));
        let at = at.unwrap_or_else(|| {
            let mut h = Row::new();
            h.insert("\0key".into(), k);
            out.push((i + 1, h, vec![]));
            out.len() - 1
        });
        for &col in head {
            if let Some(v) = cell(r, col) {
                out[at]
                    .1
                    .entry(col.to_owned())
                    .or_insert_with(|| v.to_owned());
            }
        }
        let mut line = serde_json::Map::new();
        line.insert("row".into(), json!((i + 1).to_string()));
        for (k, v) in r {
            line.insert(k.clone(), json!(v.trim()));
        }
        out[at].2.push(Value::Object(line));
    }
    out.into_iter()
        .map(|(n, mut h, lines)| {
            h.insert("lines".into(), Value::Array(lines).to_string());
            (n, h)
        })
        .collect()
}

fn lines(row: &Row) -> Vec<Row> {
    let v: Vec<Row> = row
        .get("lines")
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default();
    v
}

impl Importer for Kind {
    fn name(&self) -> &'static str {
        match self {
            Self::Core(e) => Importer::name(e),
            Self::Accounts => "accounts",
            Self::CostCentres => "cost-centres",
            Self::OpeningStock => "opening-stock",
            Self::Boms => "boms",
            Self::OpeningBalances => "opening-balances",
        }
    }

    fn permission(&self) -> &'static str {
        match self {
            Self::Core(e) => Importer::permission(e),
            Self::Accounts => "account.write",
            Self::CostCentres => "cost_centre.write",
            Self::OpeningStock => "stock.post_count",
            Self::Boms => "bom.write",
            Self::OpeningBalances => "journal.write",
        }
    }

    fn custom_entity(&self) -> Option<&'static str> {
        match self {
            Self::Core(e) => Importer::custom_entity(e),
            _ => None,
        }
    }

    fn units(&self, rows: &[Row]) -> Vec<(usize, Row)> {
        match self {
            Self::Core(e) => e.units(rows),
            Self::Boms => merge(rows, |r| up(r, "product_sku"), &["product_sku", "note"]),
            // The whole file is one journal: every row is a line, the header values come from the first row that has them.
            Self::OpeningBalances => merge(
                rows,
                |_| String::new(),
                &["company", "entry_date", "currency"],
            ),
            _ => rows
                .iter()
                .cloned()
                .enumerate()
                .map(|(i, r)| (i + 1, r))
                .collect(),
        }
    }

    async fn key_exists(
        &self,
        c: &mut PgConnection,
        row: &Row,
    ) -> Result<(String, bool), ApiError> {
        match self {
            Self::Core(e) => e.key_exists(c, row).await,
            Self::Accounts | Self::CostCentres => {
                let (table, key) = if *self == Self::Accounts {
                    ("accounts", "code")
                } else {
                    ("cost_centres", "code")
                };
                let code = cell(row, key).unwrap_or("").to_owned();
                let exists = match company(c, row).await {
                    Ok(co) => {
                        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT EXISTS (SELECT 1 FROM {table} WHERE company_id = $1 AND code = $2)"
                    )))
                        .bind(co)
                        .bind(&code)
                        .fetch_one(&mut *c)
                        .await?
                    }
                    Err(_) => false, // create_row reports the company problem
                };
                let shown = cell(row, "company").map_or(code.clone(), |n| format!("{n}/{code}"));
                Ok((shown, exists))
            }
            Self::OpeningStock => {
                let (wh, sku) = (up(row, "warehouse_code"), up(row, "product_sku"));
                let exists = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM stock_movements m
                       JOIN warehouses w ON w.tenant_id = m.tenant_id AND w.id = m.warehouse_id
                       JOIN products p ON p.tenant_id = m.tenant_id AND p.id = m.product_id
                      WHERE m.movement_type = 'opening' AND w.code = $1 AND p.sku = $2)",
                )
                .bind(&wh)
                .bind(&sku)
                .fetch_one(c)
                .await?;
                Ok((format!("{wh}|{sku}"), exists))
            }
            Self::Boms => {
                let sku = up(row, "product_sku");
                let exists = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM boms b JOIN products p ON p.tenant_id = b.tenant_id AND p.id = b.product_id WHERE p.sku = $1)",
                )
                .bind(&sku)
                .fetch_one(c)
                .await?;
                Ok((sku, exists))
            }
            Self::OpeningBalances => {
                let exists = match company(c, row).await {
                    Ok(co) => sqlx::query_scalar(
                        "SELECT EXISTS (SELECT 1 FROM journal_entries e WHERE e.company_id = $1 AND e.memo = $2
                           AND NOT EXISTS (SELECT 1 FROM journal_entries r WHERE r.tenant_id = e.tenant_id AND r.reverses_id = e.id))",
                    )
                    .bind(co)
                    .bind(OPENING_MEMO)
                    .fetch_one(&mut *c)
                    .await?,
                    Err(_) => false,
                };
                Ok(("opening-balances".into(), exists))
            }
        }
    }

    async fn create_row(
        &self,
        c: &mut PgConnection,
        actor: &Actor<'_>,
        row: &Row,
        defs: &[FieldDef],
    ) -> Result<(), ApiError> {
        let s = |k: &str| cell(row, k).unwrap_or("").to_owned();
        match self {
            Self::Core(e) => e.create_row(c, actor, row, defs).await,
            Self::Accounts => {
                let co = company(c, row).await?;
                let parent_id = match cell(row, "parent_code") {
                    Some(p) => Some(
                        lookup(
                            c,
                            ACCOUNT_BY_CODE,
                            co,
                            p,
                            "parent account (list parents before children)",
                        )
                        .await?,
                    ),
                    None => None,
                };
                create_account(
                    c,
                    actor,
                    AccountInput {
                        company_id: co,
                        code: s("code"),
                        name: s("name"),
                        account_type: s("account_type").to_lowercase(),
                        postable: flag(row, "postable", true)?,
                        parent_id,
                        requires_cost_centre: flag(row, "requires_cost_centre", false)?,
                    },
                )
                .await?;
                Ok(())
            }
            Self::CostCentres => {
                let co = company(c, row).await?;
                let parent_id = match cell(row, "parent_code") {
                    Some(p) => Some(
                        lookup(
                            c,
                            CC_BY_CODE,
                            co,
                            p,
                            "parent cost centre (list parents before children)",
                        )
                        .await?,
                    ),
                    None => None,
                };
                create_cost_centre(
                    c,
                    actor,
                    CostCentreInput {
                        company_id: co,
                        code: s("code"),
                        name: s("name"),
                        parent_id,
                        responsible_user_id: None,
                    },
                )
                .await?;
                Ok(())
            }
            Self::OpeningStock => opening_stock(c, actor, row).await,
            Self::Boms => bom(c, actor, row).await,
            Self::OpeningBalances => opening_balances(c, actor, row).await,
        }
    }
}

async fn opening_stock(c: &mut PgConnection, actor: &Actor<'_>, row: &Row) -> Result<(), ApiError> {
    let as_of = date(row, "as_of")?;
    let qty = dec(row, "quantity")?.ok_or_else(|| bad("quantity is required"))?;
    if qty <= Decimal::ZERO || qty.normalize().scale() > 4 {
        return Err(bad(
            "quantity must be above 0 with at most 4 decimal places",
        ));
    }
    let cost = dec(row, "unit_cost")?;
    if cost.is_some_and(|v| v.is_sign_negative() || v.normalize().scale() > 4) {
        return Err(bad(
            "unit_cost must be 0 or more with at most 4 decimal places",
        ));
    }
    let wh = up(row, "warehouse_code");
    let w: Option<(Uuid, Uuid, bool)> =
        sqlx::query_as("SELECT id, company_id, active FROM warehouses WHERE code = $1")
            .bind(&wh)
            .fetch_optional(&mut *c)
            .await?;
    let (warehouse_id, company_id, active) =
        w.ok_or_else(|| bad(format!("unknown warehouse '{wh}'")))?;
    if !active {
        return Err(bad("the warehouse is inactive"));
    }
    let p: Option<(Uuid, bool)> = sqlx::query_as("SELECT id, active FROM products WHERE sku = $1")
        .bind(up(row, "product_sku"))
        .fetch_optional(&mut *c)
        .await?;
    let (product_id, p_active) =
        p.ok_or_else(|| bad(format!("unknown product '{}'", up(row, "product_sku"))))?;
    if !p_active {
        return Err(bad("the product is inactive"));
    }
    let closed: Option<String> = sqlx::query_scalar(
        "SELECT name FROM fiscal_periods WHERE company_id = $1 AND $2 BETWEEN start_date AND end_date AND status = 'closed'",
    )
    .bind(company_id)
    .bind(as_of)
    .fetch_optional(&mut *c)
    .await?;
    if let Some(name) = closed {
        return Err(ApiError::Conflict(format!(
            "fiscal period {name} is closed for {as_of}"
        )));
    }
    let id = post_with(
        c,
        &Posting {
            product_id,
            warehouse_id,
            quantity: qty,
            movement_type: "opening",
            source_type: "import",
            source_id: Uuid::new_v4(),
            created_by: actor.user_id,
        },
        Some(Utc.from_utc_datetime(&as_of.and_hms_opt(0, 0, 0).expect("midnight exists"))),
        cost,
    )
    .await?;
    actor
        .record(
            c,
            "stock.opening_posted",
            "stock_movement",
            id,
            json!({ "warehouse": wh, "sku": up(row, "product_sku"), "quantity": qty.to_string(), "as_of": as_of }),
        )
        .await?;
    Ok(())
}

async fn bom(c: &mut PgConnection, actor: &Actor<'_>, row: &Row) -> Result<(), ApiError> {
    let sku = cell(row, "product_sku").ok_or_else(|| bad("product_sku is required"))?;
    let product_id = by_sku(c, sku, "finished product").await?;
    let mut out = Vec::new();
    for l in lines(row) {
        let n = l.get("row").map_or("?", String::as_str);
        let at = |m: String| bad(format!("row {n}: {m}"));
        let comp =
            cell(&l, "component_sku").ok_or_else(|| at("component_sku is required".into()))?;
        let component_product_id = by_sku(c, comp, "component")
            .await
            .map_err(|e| at(e.to_string()))?;
        let quantity_per = dec(&l, "quantity_per")
            .map_err(|e| at(e.to_string()))?
            .ok_or_else(|| at("quantity_per is required".into()))?;
        let scrap_percent = dec(&l, "scrap_percent").map_err(|e| at(e.to_string()))?;
        out.push(BomLineInput {
            component_product_id,
            quantity_per,
            scrap_percent,
        });
    }
    create_bom(
        c,
        actor,
        BomInput {
            product_id,
            note: cell(row, "note").map(str::to_owned),
            lines: out,
        },
    )
    .await?;
    Ok(())
}

async fn opening_balances(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    row: &Row,
) -> Result<(), ApiError> {
    let company_id = company(c, row).await?;
    let entry_date = date(row, "entry_date")?;
    let currency = cell(row, "currency").unwrap_or("INR").to_uppercase();
    let (mut debits, mut credits) = (Decimal::ZERO, Decimal::ZERO);
    let mut out = Vec::new();
    for l in lines(row) {
        let n = l.get("row").map_or("?", String::as_str);
        let at = |m: String| bad(format!("row {n}: {m}"));
        let code = cell(&l, "account_code").ok_or_else(|| at("account_code is required".into()))?;
        let account_id = lookup(c, ACCOUNT_BY_CODE, company_id, code, "account")
            .await
            .map_err(|e| at(e.to_string()))?;
        let debit = dec(&l, "debit")
            .map_err(|e| at(e.to_string()))?
            .unwrap_or_default();
        let credit = dec(&l, "credit")
            .map_err(|e| at(e.to_string()))?
            .unwrap_or_default();
        let cost_centre_id = match cell(&l, "cost_centre_code") {
            Some(cc) => Some(
                lookup(c, CC_BY_CODE, company_id, cc, "cost centre")
                    .await
                    .map_err(|e| at(e.to_string()))?,
            ),
            None => None,
        };
        debits += debit;
        credits += credit;
        out.push(LineInput {
            account_id,
            debit,
            credit,
            description: cell(&l, "description").map(str::to_owned),
            cost_centre_id,
        });
    }
    if debits != credits {
        return Err(bad(format!(
            "the opening balances do not balance: debits {debits}, credits {credits}"
        )));
    }
    journal::create(
        c,
        actor,
        EntryInput {
            company_id,
            entry_date,
            currency,
            memo: Some(OPENING_MEMO.into()),
            lines: out,
        },
    )
    .await?;
    Ok(())
}
