//! Jurisdiction-neutral tax engine (ADR 0043): tax codes and groups as data, tax computed in Rust on document lines,
//! per-company tax accounts, exemptions, presets and (in [`report`]) the tax summary. Accepted without a tax adviser's
//! review and with no compliance claim for any country; rates and rules belong to the organisation.
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use std::collections::{hash_map::Entry, HashMap};
use utoipa::ToSchema;
use uuid::Uuid;

pub mod compute;
pub mod report;

pub use compute::{r2, Comp, LineTax, Part, Rounding, Rule};

fn bad(m: impl Into<String>) -> ApiError {
    ApiError::Validation(m.into())
}

/// Sales documents use output codes, purchase documents input codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Output,
    Input,
}

impl Side {
    fn kind(self) -> &'static str {
        match self {
            Side::Output => "output",
            Side::Input => "input",
        }
    }
}

// ---- Settings ----

#[derive(Debug, Serialize, ToSchema)]
pub struct TaxSettings {
    /// `line` (default) or `document`; always half-up.
    pub rounding_mode: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TaxSettingsInput {
    /// `line` or `document`.
    pub rounding_mode: String,
}

pub async fn get_settings(c: &mut PgConnection) -> Result<TaxSettings, ApiError> {
    let m: Option<String> = sqlx::query_scalar("SELECT rounding_mode FROM tax_settings")
        .fetch_optional(&mut *c)
        .await?;
    Ok(TaxSettings {
        rounding_mode: m.unwrap_or_else(|| "line".into()),
    })
}

pub async fn set_settings(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: TaxSettingsInput,
) -> Result<TaxSettings, ApiError> {
    if !["line", "document"].contains(&input.rounding_mode.as_str()) {
        return Err(bad("rounding mode is line or document"));
    }
    sqlx::query(
        "INSERT INTO tax_settings (tenant_id, rounding_mode, updated_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2)
         ON CONFLICT (tenant_id) DO UPDATE SET rounding_mode = $1, updated_by = $2, updated_at = now()",
    )
    .bind(&input.rounding_mode)
    .bind(actor.user_id)
    .execute(&mut *c)
    .await?;
    actor
        .record(
            c,
            "tax_settings.updated",
            "tax_settings",
            actor.user_id,
            json!({ "rounding_mode": input.rounding_mode }),
        )
        .await?;
    get_settings(c).await
}

// ---- Codes ----

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct TaxCode {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    /// Percent, at most 4 decimal places.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub rate: Decimal,
    /// `output` (sales) or `input` (purchases).
    pub kind: String,
    /// The entered price contains the tax (sales documents only in this slice).
    pub price_inclusive: bool,
    pub valid_from: Option<NaiveDate>,
    pub valid_to: Option<NaiveDate>,
    pub active: bool,
    /// Loaded from an illustrative preset; not legal advice.
    pub illustrative: bool,
    pub created_at: DateTime<Utc>,
}

const CODE_COLS: &str =
    "id, code, name, rate, kind, price_inclusive, valid_from, valid_to, active, illustrative, created_at";

#[derive(Debug, Deserialize, ToSchema)]
pub struct TaxCodeInput {
    /// 1-20 characters, unique per organisation.
    pub code: String,
    /// 1-100 characters.
    pub name: String,
    /// Percent 0-100, at most 4 decimal places.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "20")]
    pub rate: Decimal,
    /// `output` or `input`.
    pub kind: String,
    #[serde(default)]
    pub price_inclusive: bool,
    pub valid_from: Option<NaiveDate>,
    pub valid_to: Option<NaiveDate>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TaxCodePatch {
    pub name: Option<String>,
    #[serde(default, with = "rust_decimal::serde::str_option")]
    #[schema(value_type = Option<String>)]
    pub rate: Option<Decimal>,
    pub price_inclusive: Option<bool>,
    pub active: Option<bool>,
    pub valid_from: Option<NaiveDate>,
    pub valid_to: Option<NaiveDate>,
}

fn check_rate(rate: Decimal) -> Result<(), ApiError> {
    if rate.is_sign_negative() || rate > Decimal::from(100) || rate.normalize().scale() > 4 {
        return Err(bad("rate is 0-100 percent with at most 4 decimal places"));
    }
    Ok(())
}

pub async fn list_codes(c: &mut PgConnection) -> Result<Vec<TaxCode>, ApiError> {
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CODE_COLS} FROM tax_codes ORDER BY kind, code"
    )))
    .fetch_all(&mut *c)
    .await?)
}

pub async fn get_code(c: &mut PgConnection, id: Uuid) -> Result<TaxCode, ApiError> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CODE_COLS} FROM tax_codes WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or(ApiError::NotFound("tax code"))
}

async fn insert_code(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: &TaxCodeInput,
    illustrative: bool,
) -> Result<Option<Uuid>, ApiError> {
    let code = input.code.trim();
    let name = input.name.trim();
    if code.is_empty() || code.chars().count() > 20 {
        return Err(bad("code must be 1-20 characters"));
    }
    if name.is_empty() || name.chars().count() > 100 {
        return Err(bad("name must be 1-100 characters"));
    }
    check_rate(input.rate)?;
    if !["output", "input"].contains(&input.kind.as_str()) {
        return Err(bad("kind is output or input"));
    }
    if let (Some(f), Some(t)) = (input.valid_from, input.valid_to) {
        if t < f {
            return Err(bad("valid-to must not be before valid-from"));
        }
    }
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO tax_codes (tenant_id, code, name, rate, kind, price_inclusive, valid_from, valid_to, illustrative, created_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8, $9)
         ON CONFLICT (tenant_id, code) DO NOTHING RETURNING id",
    )
    .bind(code)
    .bind(name)
    .bind(input.rate)
    .bind(&input.kind)
    .bind(input.price_inclusive)
    .bind(input.valid_from)
    .bind(input.valid_to)
    .bind(illustrative)
    .bind(actor.user_id)
    .fetch_optional(&mut *c)
    .await?;
    if let Some(id) = id {
        actor
            .record(
                c,
                "tax_code.created",
                "tax_code",
                id,
                json!({ "code": code, "rate": input.rate.to_string(), "kind": input.kind, "illustrative": illustrative }),
            )
            .await?;
    }
    Ok(id)
}

pub async fn create_code(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: TaxCodeInput,
) -> Result<TaxCode, ApiError> {
    let id = insert_code(c, actor, &input, false)
        .await?
        .ok_or_else(|| ApiError::Conflict("a tax code with that code already exists".into()))?;
    get_code(c, id).await
}

/// Documents keep a snapshot of the rate they used, so editing a code never changes a posted document.
pub async fn update_code(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    p: TaxCodePatch,
) -> Result<TaxCode, ApiError> {
    let cur = get_code(c, id).await?;
    if let Some(n) = &p.name {
        if n.trim().is_empty() || n.chars().count() > 100 {
            return Err(bad("name must be 1-100 characters"));
        }
    }
    if let Some(r) = p.rate {
        check_rate(r)?;
    }
    let from = p.valid_from.or(cur.valid_from);
    let to = p.valid_to.or(cur.valid_to);
    if matches!((from, to), (Some(f), Some(t)) if t < f) {
        return Err(bad("valid-to must not be before valid-from"));
    }
    sqlx::query(
        "UPDATE tax_codes SET name = COALESCE($2, name), rate = COALESCE($3, rate), price_inclusive = COALESCE($4, price_inclusive),
           active = COALESCE($5, active), valid_from = $6, valid_to = $7 WHERE id = $1",
    )
    .bind(id)
    .bind(p.name.as_deref().map(str::trim))
    .bind(p.rate)
    .bind(p.price_inclusive)
    .bind(p.active)
    .bind(from)
    .bind(to)
    .execute(&mut *c)
    .await?;
    actor
        .record(
            c,
            "tax_code.updated",
            "tax_code",
            id,
            json!({ "code": cur.code, "rate": p.rate.map(|r| r.to_string()), "active": p.active }),
        )
        .await?;
    get_code(c, id).await
}

// ---- Accounts per code and company ----

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct TaxCodeAccount {
    pub tax_code_id: Uuid,
    pub company_id: Uuid,
    pub account_id: Uuid,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TaxCodeAccountInput {
    pub company_id: Uuid,
    pub account_id: Uuid,
}

pub async fn list_code_accounts(c: &mut PgConnection) -> Result<Vec<TaxCodeAccount>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT tax_code_id, company_id, account_id FROM tax_code_accounts ORDER BY company_id, tax_code_id",
    )
    .fetch_all(&mut *c)
    .await?)
}

/// Output codes post to a liability account, input codes to an asset account; both must be postable and active.
pub async fn set_code_account(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    code_id: Uuid,
    input: TaxCodeAccountInput,
) -> Result<TaxCodeAccount, ApiError> {
    let code = get_code(c, code_id).await?;
    let acct: Option<(String, bool, bool)> = sqlx::query_as(
        "SELECT account_type, postable, active FROM accounts WHERE id = $1 AND company_id = $2",
    )
    .bind(input.account_id)
    .bind(input.company_id)
    .fetch_optional(&mut *c)
    .await?;
    let (ty, postable, active) =
        acct.ok_or_else(|| bad("the account does not exist in that company"))?;
    let want = if code.kind == "output" {
        "liability"
    } else {
        "asset"
    };
    if ty != want || !postable || !active {
        return Err(bad(format!(
            "a {} tax code posts to an active, postable {want} account",
            code.kind
        )));
    }
    sqlx::query(
        "INSERT INTO tax_code_accounts (tenant_id, tax_code_id, company_id, account_id)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3)
         ON CONFLICT (tenant_id, tax_code_id, company_id) DO UPDATE SET account_id = $3",
    )
    .bind(code_id)
    .bind(input.company_id)
    .bind(input.account_id)
    .execute(&mut *c)
    .await?;
    actor
        .record(
            c,
            "tax_code.account_set",
            "tax_code",
            code_id,
            json!({ "company_id": input.company_id, "account_id": input.account_id }),
        )
        .await?;
    Ok(TaxCodeAccount {
        tax_code_id: code_id,
        company_id: input.company_id,
        account_id: input.account_id,
    })
}

// ---- Groups ----

#[derive(Debug, Serialize, ToSchema)]
pub struct GroupMember {
    pub position: i32,
    pub tax_code_id: Uuid,
    pub code: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub rate: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TaxGroup {
    pub id: Uuid,
    pub code: String,
    pub name: String,
    pub kind: String,
    /// Each member's base includes the tax of the members before it.
    pub compounding: bool,
    pub active: bool,
    /// The members' shared pricing flag.
    pub price_inclusive: bool,
    pub members: Vec<GroupMember>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TaxGroupInput {
    pub code: String,
    pub name: String,
    #[serde(default)]
    pub compounding: bool,
    /// 1-10 codes of one kind with the same pricing flag, in the order they apply.
    pub tax_code_ids: Vec<Uuid>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TaxGroupPatch {
    pub name: Option<String>,
    pub active: Option<bool>,
}

#[derive(sqlx::FromRow)]
struct GroupRow {
    id: Uuid,
    code: String,
    name: String,
    kind: String,
    compounding: bool,
    active: bool,
}

#[derive(sqlx::FromRow)]
struct MemberRow {
    group_id: Uuid,
    position: i32,
    tax_code_id: Uuid,
    code: String,
    rate: Decimal,
    price_inclusive: bool,
}

async fn load_groups(c: &mut PgConnection, only: Option<Uuid>) -> Result<Vec<TaxGroup>, ApiError> {
    let groups: Vec<GroupRow> = sqlx::query_as(
        "SELECT id, code, name, kind, compounding, active FROM tax_groups WHERE ($1::uuid IS NULL OR id = $1) ORDER BY kind, code",
    )
    .bind(only)
    .fetch_all(&mut *c)
    .await?;
    let members: Vec<MemberRow> = sqlx::query_as(
        "SELECT m.group_id, m.position, m.tax_code_id, t.code, t.rate, t.price_inclusive
         FROM tax_group_members m JOIN tax_codes t ON t.tenant_id = m.tenant_id AND t.id = m.tax_code_id
         WHERE ($1::uuid IS NULL OR m.group_id = $1) ORDER BY m.group_id, m.position",
    )
    .bind(only)
    .fetch_all(&mut *c)
    .await?;
    Ok(groups
        .into_iter()
        .map(|g| {
            let ms: Vec<&MemberRow> = members.iter().filter(|m| m.group_id == g.id).collect();
            TaxGroup {
                price_inclusive: ms.first().is_some_and(|m| m.price_inclusive),
                members: ms
                    .iter()
                    .map(|m| GroupMember {
                        position: m.position,
                        tax_code_id: m.tax_code_id,
                        code: m.code.clone(),
                        rate: m.rate,
                    })
                    .collect(),
                id: g.id,
                code: g.code,
                name: g.name,
                kind: g.kind,
                compounding: g.compounding,
                active: g.active,
            }
        })
        .collect())
}

pub async fn list_groups(c: &mut PgConnection) -> Result<Vec<TaxGroup>, ApiError> {
    load_groups(c, None).await
}

async fn get_group(c: &mut PgConnection, id: Uuid) -> Result<TaxGroup, ApiError> {
    load_groups(c, Some(id))
        .await?
        .pop()
        .ok_or(ApiError::NotFound("tax group"))
}

pub async fn create_group(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: TaxGroupInput,
) -> Result<TaxGroup, ApiError> {
    let code = input.code.trim();
    let name = input.name.trim();
    if code.is_empty() || code.chars().count() > 20 || name.is_empty() || name.chars().count() > 100
    {
        return Err(bad("code is 1-20 characters and name 1-100"));
    }
    if input.tax_code_ids.is_empty() || input.tax_code_ids.len() > 10 {
        return Err(bad("a group has 1-10 tax codes"));
    }
    let mut codes = Vec::new();
    for (i, id) in input.tax_code_ids.iter().enumerate() {
        if input.tax_code_ids[..i].contains(id) {
            return Err(bad("a tax code is listed twice"));
        }
        codes.push(get_code(c, *id).await?);
    }
    let kind = codes[0].kind.clone();
    if codes.iter().any(|t| t.kind != kind) {
        return Err(bad("all codes of a group are output or all are input"));
    }
    if codes
        .iter()
        .any(|t| t.price_inclusive != codes[0].price_inclusive)
    {
        return Err(bad(
            "all codes of a group share the same inclusive/exclusive pricing",
        ));
    }
    let id: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO tax_groups (tenant_id, code, name, kind, compounding, created_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5)
         ON CONFLICT (tenant_id, code) DO NOTHING RETURNING id",
    )
    .bind(code)
    .bind(name)
    .bind(&kind)
    .bind(input.compounding)
    .bind(actor.user_id)
    .fetch_optional(&mut *c)
    .await?;
    let id =
        id.ok_or_else(|| ApiError::Conflict("a tax group with that code already exists".into()))?;
    for (i, t) in codes.iter().enumerate() {
        sqlx::query(
            "INSERT INTO tax_group_members (tenant_id, group_id, position, tax_code_id, kind)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4)",
        )
        .bind(id)
        .bind(i as i32 + 1)
        .bind(t.id)
        .bind(&kind)
        .execute(&mut *c)
        .await?;
    }
    actor
        .record(
            c,
            "tax_group.created",
            "tax_group",
            id,
            json!({ "code": code, "compounding": input.compounding, "codes": codes.iter().map(|t| t.code.clone()).collect::<Vec<_>>() }),
        )
        .await?;
    get_group(c, id).await
}

pub async fn update_group(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    p: TaxGroupPatch,
) -> Result<TaxGroup, ApiError> {
    let cur = get_group(c, id).await?;
    if let Some(n) = &p.name {
        if n.trim().is_empty() || n.chars().count() > 100 {
            return Err(bad("name must be 1-100 characters"));
        }
    }
    sqlx::query("UPDATE tax_groups SET name = COALESCE($2, name), active = COALESCE($3, active) WHERE id = $1")
        .bind(id)
        .bind(p.name.as_deref().map(str::trim))
        .bind(p.active)
        .execute(&mut *c)
        .await?;
    actor
        .record(
            c,
            "tax_group.updated",
            "tax_group",
            id,
            json!({ "code": cur.code, "active": p.active }),
        )
        .await?;
    get_group(c, id).await
}

// ---- Presets ----

/// An illustrative sample, not legal advice.
#[derive(Debug, Serialize, ToSchema)]
pub struct Preset {
    pub key: &'static str,
    pub name: &'static str,
    pub rate: &'static str,
}

pub const PRESETS: [Preset; 4] = [
    Preset {
        key: "STD20",
        name: "Standard 20%",
        rate: "20",
    },
    Preset {
        key: "RED5",
        name: "Reduced 5%",
        rate: "5",
    },
    Preset {
        key: "ZERO",
        name: "Zero 0%",
        rate: "0",
    },
    Preset {
        key: "EXEMPT",
        name: "Exempt",
        rate: "0",
    },
];

/// Loads each preset as one output and one input code (`STD20-OUT`, `STD20-IN`, ...). Existing codes are left alone.
/// Returns how many codes were created.
pub async fn load_presets(c: &mut PgConnection, actor: &Actor<'_>) -> Result<u32, ApiError> {
    let mut n = 0;
    for p in &PRESETS {
        for (suffix, kind, label) in [("OUT", "output", "sales"), ("IN", "input", "purchases")] {
            let input = TaxCodeInput {
                code: format!("{}-{suffix}", p.key),
                name: format!("{} ({label}, illustrative)", p.name),
                rate: p.rate.parse().expect("preset rates are numbers"),
                kind: kind.into(),
                price_inclusive: false,
                valid_from: None,
                valid_to: None,
            };
            if insert_code(c, actor, &input, true).await?.is_some() {
                n += 1;
            }
        }
    }
    Ok(n)
}

// ---- Exemptions and product defaults ----

#[derive(Debug, Deserialize, ToSchema)]
pub struct ExemptionInput {
    pub exempt: bool,
    /// Required when exempt; at most 200 characters.
    pub reason: Option<String>,
}

/// Flags a customer or supplier (`party` is `customer` or `supplier`) as tax exempt; their documents then compute zero tax.
pub async fn set_exemption(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    party: &str,
    id: Uuid,
    input: ExemptionInput,
) -> Result<(), ApiError> {
    let reason = input
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty());
    if input.exempt && reason.is_none() {
        return Err(bad("an exemption needs a reason"));
    }
    if reason.is_some_and(|r| r.chars().count() > 200) {
        return Err(bad("the reason is at most 200 characters"));
    }
    let reason = if input.exempt { reason } else { None };
    let q = match party {
        "customer" => "UPDATE customers SET tax_exempt = $2, tax_exempt_reason = $3 WHERE id = $1",
        "supplier" => "UPDATE suppliers SET tax_exempt = $2, tax_exempt_reason = $3 WHERE id = $1",
        _ => return Err(bad("party is customer or supplier")),
    };
    let r = sqlx::query(q)
        .bind(id)
        .bind(input.exempt)
        .bind(reason)
        .execute(&mut *c)
        .await?;
    if r.rows_affected() == 0 {
        return Err(ApiError::NotFound("party"));
    }
    actor
        .record(
            c,
            "tax_exemption.set",
            party,
            id,
            json!({ "exempt": input.exempt, "reason": reason }),
        )
        .await?;
    Ok(())
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ProductDefaultsInput {
    /// An output code used on sales lines that name no tax. `null` clears it.
    pub output_tax_code_id: Option<Uuid>,
    /// An input code used on purchase lines that name no tax. `null` clears it.
    pub input_tax_code_id: Option<Uuid>,
}

pub async fn set_product_defaults(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    product_id: Uuid,
    input: ProductDefaultsInput,
) -> Result<(), ApiError> {
    for (id, kind) in [
        (input.output_tax_code_id, "output"),
        (input.input_tax_code_id, "input"),
    ] {
        if let Some(id) = id {
            if get_code(c, id).await?.kind != kind {
                return Err(bad(format!("the {kind} default must be an {kind} code")));
            }
        }
    }
    let r = sqlx::query(
        "UPDATE products SET default_output_tax_code_id = $2, default_input_tax_code_id = $3 WHERE id = $1",
    )
    .bind(product_id)
    .bind(input.output_tax_code_id)
    .bind(input.input_tax_code_id)
    .execute(&mut *c)
    .await?;
    if r.rows_affected() == 0 {
        return Err(ApiError::NotFound("product"));
    }
    actor
        .record(
            c,
            "product.tax_defaults_set",
            "product",
            product_id,
            json!({ "output": input.output_tax_code_id, "input": input.input_tax_code_id }),
        )
        .await?;
    Ok(())
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ProductDefaults {
    pub product_id: Uuid,
    pub output_tax_code_id: Option<Uuid>,
    pub input_tax_code_id: Option<Uuid>,
}

pub async fn get_product_defaults(
    c: &mut PgConnection,
    product_id: Uuid,
) -> Result<ProductDefaults, ApiError> {
    sqlx::query_as(
        "SELECT id AS product_id, default_output_tax_code_id AS output_tax_code_id, default_input_tax_code_id AS input_tax_code_id
         FROM products WHERE id = $1",
    )
    .bind(product_id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or(ApiError::NotFound("product"))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Exemption {
    pub party_id: Uuid,
    pub exempt: bool,
    pub reason: Option<String>,
}

pub async fn get_exemption(
    c: &mut PgConnection,
    party: &str,
    id: Uuid,
) -> Result<Exemption, ApiError> {
    let q = match party {
        "customer" => "SELECT id AS party_id, tax_exempt AS exempt, tax_exempt_reason AS reason FROM customers WHERE id = $1",
        "supplier" => "SELECT id AS party_id, tax_exempt AS exempt, tax_exempt_reason AS reason FROM suppliers WHERE id = $1",
        _ => return Err(bad("party is customer or supplier")),
    };
    sqlx::query_as(q)
        .bind(id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(ApiError::NotFound("party"))
}

// ---- Computing a document's tax ----

/// What a line asks for. At most one of the three; none means the product's default for the side.
#[derive(Debug, Clone, Default)]
pub struct Selection {
    pub tax_code_id: Option<Uuid>,
    pub tax_group_id: Option<Uuid>,
    /// The old per-line rate in percent: an ad-hoc code.
    pub tax_rate: Option<Decimal>,
}

#[derive(Debug, Clone)]
pub struct LineIn {
    pub product_id: Uuid,
    /// The line total as entered: `round(quantity * unit_price, 2)`.
    pub amount: Decimal,
    pub sel: Selection,
}

#[derive(Debug, Clone)]
pub struct LineOut {
    pub tax_code_id: Option<Uuid>,
    pub tax_group_id: Option<Uuid>,
    pub inclusive: bool,
    pub tax: Decimal,
    pub parts: Vec<Part>,
}

fn usable(t: &TaxCode, side: Side, date: NaiveDate) -> Result<(), String> {
    if t.kind != side.kind() {
        return Err(format!("tax code {} is an {} code", t.code, t.kind));
    }
    if !t.active {
        return Err(format!("tax code {} is inactive", t.code));
    }
    if t.valid_from.is_some_and(|f| date < f) || t.valid_to.is_some_and(|e| date > e) {
        return Err(format!("tax code {} is not valid on {date}", t.code));
    }
    Ok(())
}

/// Computes the tax of every line of a document in one go (so document rounding sees the whole document). Resolves
/// codes and groups at `date`, applies the party's exemption and the tenant's rounding mode. `allow_inclusive` is false
/// on purchase documents (ADR 0043). Errors name the line.
pub async fn compute_lines(
    c: &mut PgConnection,
    side: Side,
    party_id: Uuid,
    date: NaiveDate,
    lines: &[LineIn],
    allow_inclusive: bool,
) -> Result<Vec<LineOut>, ApiError> {
    let mode = if get_settings(c).await?.rounding_mode == "document" {
        Rounding::Document
    } else {
        Rounding::Line
    };
    let party = if side == Side::Output {
        "customer"
    } else {
        "supplier"
    };
    let exempt = get_exemption(c, party, party_id).await?.exempt;
    let mut codes: HashMap<Uuid, TaxCode> = HashMap::new();
    let mut groups: HashMap<Uuid, TaxGroup> = HashMap::new();
    let mut outs = Vec::new();
    let mut rules = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        let n = i + 1;
        let err = |m: String| bad(format!("line {n}: {m}"));
        let s = &l.sel;
        if [
            s.tax_code_id.is_some(),
            s.tax_group_id.is_some(),
            s.tax_rate.is_some(),
        ]
        .iter()
        .filter(|b| **b)
        .count()
            > 1
        {
            return Err(err(
                "give a tax code, a tax group or a rate, not several".into()
            ));
        }
        let mut sel = s.clone();
        if sel.tax_code_id.is_none() && sel.tax_group_id.is_none() && sel.tax_rate.is_none() {
            let d = get_product_defaults(c, l.product_id).await?;
            sel.tax_code_id = if side == Side::Output {
                d.output_tax_code_id
            } else {
                d.input_tax_code_id
            };
        }
        let mut rule = None;
        if let Some(id) = sel.tax_code_id {
            if let Entry::Vacant(e) = codes.entry(id) {
                let t = get_code(c, id)
                    .await
                    .map_err(|_| err("the tax code does not exist".into()))?;
                e.insert(t);
            }
            let t = &codes[&id];
            usable(t, side, date).map_err(&err)?;
            rule = Some(Rule {
                inclusive: t.price_inclusive,
                compounding: false,
                comps: vec![Comp {
                    code_id: Some(t.id),
                    code: Some(t.code.clone()),
                    rate: t.rate,
                }],
            });
        } else if let Some(id) = sel.tax_group_id {
            if let Entry::Vacant(e) = groups.entry(id) {
                let g = get_group(c, id)
                    .await
                    .map_err(|_| err("the tax group does not exist".into()))?;
                e.insert(g);
            }
            let g = &groups[&id];
            if !g.active || g.kind != side.kind() {
                return Err(err(format!(
                    "tax group {} is inactive or of the wrong kind",
                    g.code
                )));
            }
            let mut comps = Vec::new();
            for m in &g.members {
                if let Entry::Vacant(e) = codes.entry(m.tax_code_id) {
                    e.insert(get_code(c, m.tax_code_id).await?);
                }
                let t = &codes[&m.tax_code_id];
                usable(t, side, date).map_err(&err)?;
                comps.push(Comp {
                    code_id: Some(t.id),
                    code: Some(t.code.clone()),
                    rate: t.rate,
                });
            }
            rule = Some(Rule {
                inclusive: g.price_inclusive,
                compounding: g.compounding,
                comps,
            });
        } else if let Some(rate) = sel.tax_rate {
            rule = Some(Rule {
                inclusive: false,
                compounding: false,
                comps: vec![Comp {
                    code_id: None,
                    code: None,
                    rate,
                }],
            });
        }
        if let Some(r) = &rule {
            if r.inclusive && !allow_inclusive {
                return Err(err(
                    "inclusive pricing is not supported on purchase documents".into(),
                ));
            }
        }
        outs.push(LineOut {
            tax_code_id: sel.tax_code_id,
            tax_group_id: sel.tax_group_id,
            inclusive: rule.as_ref().is_some_and(|r| r.inclusive && !exempt),
            tax: Decimal::ZERO,
            parts: vec![],
        });
        rules.push(if exempt { None } else { rule });
    }
    let amounts: Vec<Decimal> = lines.iter().map(|l| l.amount).collect();
    for (o, t) in outs
        .iter_mut()
        .zip(compute::compute(&amounts, &rules, mode))
    {
        o.tax = t.tax;
        o.parts = t.parts;
    }
    Ok(outs)
}

// ---- Invoice snapshots and posting ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doc {
    CustomerInvoice,
    SupplierInvoice,
}

/// Writes the snapshot rows of one invoice line (draft only; the database refuses otherwise).
pub async fn write_parts(
    c: &mut PgConnection,
    doc: Doc,
    invoice_id: Uuid,
    line_no: i32,
    parts: &[Part],
) -> Result<(), ApiError> {
    let q = match doc {
        Doc::CustomerInvoice => "INSERT INTO customer_invoice_line_taxes (tenant_id, invoice_id, line_no, tax_code_id, code, rate, base, amount)
            VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7)",
        Doc::SupplierInvoice => "INSERT INTO supplier_invoice_line_taxes (tenant_id, invoice_id, line_no, tax_code_id, code, rate, base, amount)
            VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7)",
    };
    for p in parts {
        sqlx::query(q)
            .bind(invoice_id)
            .bind(line_no)
            .bind(p.code_id)
            .bind(&p.code)
            .bind(p.rate)
            .bind(p.base)
            .bind(p.amount)
            .execute(&mut *c)
            .await?;
    }
    Ok(())
}

/// One journal line to book for a coded tax.
#[derive(Debug, Clone)]
pub struct TaxPosting {
    pub code: String,
    pub account_id: Uuid,
    pub amount: Decimal,
}

/// The invoice's coded tax, summed per code with the company's tax account for each. A coded tax without a mapped
/// account is refused (409); ad-hoc rates have no account and are not returned (they stay inside revenue/expense).
pub async fn postings(
    c: &mut PgConnection,
    doc: Doc,
    invoice_id: Uuid,
    company_id: Uuid,
) -> Result<Vec<TaxPosting>, ApiError> {
    let q = match doc {
        Doc::CustomerInvoice => "SELECT t.tax_code_id, c.code, sum(t.amount) FROM customer_invoice_line_taxes t
            JOIN tax_codes c ON c.tenant_id = t.tenant_id AND c.id = t.tax_code_id
            WHERE t.invoice_id = $1 GROUP BY t.tax_code_id, c.code HAVING sum(t.amount) > 0 ORDER BY c.code",
        Doc::SupplierInvoice => "SELECT t.tax_code_id, c.code, sum(t.amount) FROM supplier_invoice_line_taxes t
            JOIN tax_codes c ON c.tenant_id = t.tenant_id AND c.id = t.tax_code_id
            WHERE t.invoice_id = $1 GROUP BY t.tax_code_id, c.code HAVING sum(t.amount) > 0 ORDER BY c.code",
    };
    let rows: Vec<(Uuid, String, Decimal)> = sqlx::query_as(q)
        .bind(invoice_id)
        .fetch_all(&mut *c)
        .await?;
    let mut out = Vec::new();
    for (code_id, code, amount) in rows {
        let account: Option<Uuid> = sqlx::query_scalar(
            "SELECT account_id FROM tax_code_accounts WHERE tax_code_id = $1 AND company_id = $2",
        )
        .bind(code_id)
        .bind(company_id)
        .fetch_optional(&mut *c)
        .await?;
        let account_id = account.ok_or_else(|| {
            ApiError::Conflict(format!(
                "tax code {code} has no tax account for this company; set it under Finance > Tax codes"
            ))
        })?;
        out.push(TaxPosting {
            code,
            account_id,
            amount,
        });
    }
    Ok(out)
}

/// The invoice lines' coded tax rows, for display (`code` is `None` for an ad-hoc rate).
#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct LineTaxRow {
    pub line_no: i32,
    pub tax_code_id: Option<Uuid>,
    pub code: Option<String>,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub rate: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub base: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub amount: Decimal,
}

pub async fn line_taxes(
    c: &mut PgConnection,
    doc: Doc,
    invoice_id: Uuid,
) -> Result<Vec<LineTaxRow>, ApiError> {
    let q = match doc {
        Doc::CustomerInvoice => "SELECT line_no, tax_code_id, code, rate, base, amount FROM customer_invoice_line_taxes WHERE invoice_id = $1 ORDER BY line_no, code",
        Doc::SupplierInvoice => "SELECT line_no, tax_code_id, code, rate, base, amount FROM supplier_invoice_line_taxes WHERE invoice_id = $1 ORDER BY line_no, code",
    };
    Ok(sqlx::query_as(q)
        .bind(invoice_id)
        .fetch_all(&mut *c)
        .await?)
}
