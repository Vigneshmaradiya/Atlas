//! The setup wizard: an industry pack (what to switch on and seed) applied once per organisation, and the checklist
//! of what a new organisation still has to do, computed from real data.
use atlas_audit::Actor;
use atlas_errors::{validate, ApiError};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

/// A starting configuration. Versioned so a later change to a pack is visible in `tenant_setup.pack_version`.
struct Pack {
    id: &'static str,
    label: &'static str,
    about: &'static str,
    version: i32,
    /// Switchable modules to leave on; every other switchable module is switched off.
    modules: &'static [&'static str],
    units: &'static [(&'static str, &'static str)],
    warehouse: Option<(&'static str, &'static str)>,
    /// Standard roles (already seeded for every organisation) worth handing out first.
    roles: &'static [&'static str],
}

const PACKS: &[Pack] = &[
    Pack {
        id: "trading",
        label: "Trading",
        about: "Buy and sell goods: purchasing, stock, sales and accounts.",
        version: 1,
        modules: &["inventory", "procurement", "sales", "finance"],
        units: &[("PCS", "Pieces"), ("KG", "Kilogram"), ("BOX", "Box")],
        warehouse: Some(("MAIN", "Main warehouse")),
        roles: &["buyer", "storekeeper", "sales_clerk", "accountant"],
    },
    Pack {
        id: "manufacturing",
        label: "Manufacturing",
        about: "Make goods from components: bills of materials, production orders, stock and purchasing.",
        version: 1,
        modules: &["inventory", "procurement", "sales", "finance", "manufacturing"],
        units: &[("PCS", "Pieces"), ("KG", "Kilogram"), ("M", "Metre"), ("L", "Litre")],
        warehouse: Some(("MAIN", "Main warehouse")),
        roles: &["buyer", "storekeeper", "production_planner", "accountant"],
    },
    Pack {
        id: "services",
        label: "Services",
        about: "Sell time and expertise: accounts and cost centres, no stock.",
        version: 1,
        modules: &["finance", "controlling"],
        units: &[("HR", "Hour"), ("DAY", "Day"), ("PCS", "Pieces")],
        warehouse: None,
        roles: &["accountant", "viewer"],
    },
    Pack {
        id: "retail",
        label: "Retail",
        about: "Sell goods from a shop: stock, purchasing, sales and accounts.",
        version: 1,
        modules: &["inventory", "procurement", "sales", "finance"],
        units: &[("PCS", "Pieces"), ("BOX", "Box"), ("KG", "Kilogram")],
        warehouse: Some(("STORE", "Store")),
        roles: &["sales_clerk", "storekeeper", "accountant"],
    },
];

/// Switchable modules, dependents first: the order they can be switched off in. Reversed, the order to switch on.
const OFF_ORDER: &[&str] = &[
    "manufacturing",
    "controlling",
    "sales",
    "procurement",
    "finance",
    "inventory",
];

#[derive(Debug, Serialize, ToSchema)]
pub struct PackInfo {
    pub id: String,
    pub label: String,
    pub about: String,
    pub version: i32,
    /// Switchable modules that stay on.
    pub modules: Vec<String>,
    /// Unit codes created.
    pub units: Vec<String>,
    /// The warehouse created (code and name), if any.
    pub warehouse: Option<String>,
    /// Standard roles to hand out first.
    pub roles: Vec<String>,
}

pub fn packs() -> Vec<PackInfo> {
    let own = |v: &[&str]| v.iter().map(|s| s.to_string()).collect();
    PACKS
        .iter()
        .map(|p| PackInfo {
            id: p.id.into(),
            label: p.label.into(),
            about: p.about.into(),
            version: p.version,
            modules: own(p.modules),
            units: p.units.iter().map(|u| u.0.to_string()).collect(),
            warehouse: p.warehouse.map(|w| format!("{} {}", w.0, w.1)),
            roles: own(p.roles),
        })
        .collect()
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetupInput {
    /// 1-200 characters. Becomes the name of the first company.
    pub organisation_name: String,
    /// Two letters (ISO 3166), e.g. `GB`.
    pub country: String,
    /// Three letters (ISO 4217), e.g. `GBP`.
    pub currency: String,
    /// 1 (January) to 12. The 12 monthly periods are those of the fiscal year that contains today.
    pub fiscal_year_start_month: i16,
    /// One of `GET /setup/packs`.
    pub industry_pack: String,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct SetupRecord {
    pub organisation_name: String,
    pub company_id: Uuid,
    pub country: String,
    pub currency: String,
    pub fiscal_year_start_month: i16,
    pub industry_pack: String,
    pub pack_version: i32,
    pub applied_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SetupResult {
    /// False when the organisation had already been set up: nothing was changed and `setup` is what was applied before.
    pub applied: bool,
    pub setup: SetupRecord,
}

fn bad(m: &str) -> ApiError {
    ApiError::Validation(m.into())
}

fn letters(raw: &str, n: usize, what: &str) -> Result<String, ApiError> {
    let v = raw.trim().to_uppercase();
    if v.len() == n && v.chars().all(|c| c.is_ascii_uppercase()) {
        Ok(v)
    } else {
        Err(bad(&format!("{what} must be {n} letters")))
    }
}

fn month_start(year: i32, month0: i32) -> NaiveDate {
    NaiveDate::from_ymd_opt(
        year + month0.div_euclid(12),
        (month0.rem_euclid(12) + 1) as u32,
        1,
    )
    .expect("valid month")
}

/// Twelve monthly periods of the fiscal year that contains `today`.
fn year_periods(today: NaiveDate, start_month: u32) -> Vec<(String, NaiveDate, NaiveDate)> {
    let year = if today.month() >= start_month {
        today.year()
    } else {
        today.year() - 1
    };
    let first = start_month as i32 - 1;
    (0..12)
        .map(|i| {
            let (s, e) = (
                month_start(year, first + i),
                month_start(year, first + i + 1),
            );
            (
                format!("{}-{:02}", s.year(), s.month()),
                s,
                e.pred_opt().expect("date"),
            )
        })
        .collect()
}

const RECORD: &str = "SELECT organisation_name, company_id, country, currency, fiscal_year_start_month, industry_pack, pack_version, applied_at FROM tenant_setup";

/// Sets up a new organisation in the caller's transaction: company, chart of accounts, fiscal periods, units,
/// a warehouse and the modules of the chosen pack. Everything commits or nothing does. Running it again returns the
/// first result unchanged (`applied: false`); an organisation that already has a company is refused (409).
pub async fn apply(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: SetupInput,
) -> Result<SetupResult, ApiError> {
    let name = validate::name_in(&input.organisation_name, 200, "organisation_name")?;
    let country = letters(&input.country, 2, "country")?;
    let currency = letters(&input.currency, 3, "currency")?;
    if !(1..=12).contains(&input.fiscal_year_start_month) {
        return Err(bad("fiscal year start must be a month from 1 to 12"));
    }
    let pack = PACKS
        .iter()
        .find(|p| p.id == input.industry_pack)
        .ok_or_else(|| bad("unknown industry pack"))?;

    atlas_administration::lock_tenant(&mut *c).await?;
    if let Some(setup) = sqlx::query_as(RECORD).fetch_optional(&mut *c).await? {
        return Ok(SetupResult {
            applied: false,
            setup,
        });
    }
    let has_company: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM companies)")
        .fetch_one(&mut *c)
        .await?;
    if has_company {
        return Err(ApiError::Conflict(
            "this organisation already has a company, so it is not new".into(),
        ));
    }

    let company = atlas_organisation::create_company(
        &mut *c,
        actor,
        atlas_organisation::NewCompany { name: name.clone() },
    )
    .await?;
    atlas_currency::set_base_currency(&mut *c, actor, company.id, &currency).await?;
    atlas_finance::apply_template(&mut *c, actor, company.id).await?;
    let periods = year_periods(
        Utc::now().date_naive(),
        input.fiscal_year_start_month as u32,
    );
    // The fiscal year first (it names the legal document numbers), then its twelve periods inside it.
    if let (Some(first), Some(last)) = (periods.first(), periods.last()) {
        atlas_finance::fiscal::create_year(
            &mut *c,
            actor,
            atlas_finance::fiscal::FiscalYearInput {
                company_id: company.id,
                label: None,
                start_date: Some(first.1),
                end_date: Some(last.2),
            },
        )
        .await?;
    }
    for (label, start, end) in periods {
        atlas_finance::create_period(
            &mut *c,
            actor,
            atlas_finance::PeriodInput {
                company_id: company.id,
                name: label,
                start_date: start,
                end_date: end,
            },
        )
        .await?;
    }
    for (code, uname) in pack.units {
        atlas_master_data::create_unit(
            &mut *c,
            actor,
            atlas_master_data::NewUnit {
                code: (*code).into(),
                name: (*uname).into(),
            },
        )
        .await?;
    }
    if let Some((code, wname)) = pack.warehouse {
        atlas_organisation::create_warehouse(
            &mut *c,
            actor,
            atlas_organisation::NewWarehouse {
                company_id: company.id,
                code: code.into(),
                name: wname.into(),
            },
        )
        .await?;
    }
    set_modules(&mut *c, actor, pack).await?;

    sqlx::query(
        "INSERT INTO tenant_setup (tenant_id, organisation_name, company_id, country, currency, fiscal_year_start_month, industry_pack, pack_version, applied_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(&name)
    .bind(company.id)
    .bind(&country)
    .bind(&currency)
    .bind(input.fiscal_year_start_month)
    .bind(pack.id)
    .bind(pack.version)
    .bind(actor.user_id)
    .execute(&mut *c)
    .await?;
    actor
        .record(&mut *c, "setup.applied", "tenant_setup", company.id, serde_json::json!({ "pack": pack.id, "version": pack.version, "country": country, "currency": currency }))
        .await?;
    let setup = sqlx::query_as(RECORD).fetch_one(&mut *c).await?;
    Ok(SetupResult {
        applied: true,
        setup,
    })
}

/// Brings the switchable modules to exactly the pack's set: dependents are switched off before what they need, and
/// what the pack wants on is switched on before what needs it.
async fn set_modules(c: &mut PgConnection, actor: &Actor<'_>, pack: &Pack) -> Result<(), ApiError> {
    let now_on = |rows: &[atlas_administration::ModuleRow], id: &str| {
        rows.iter().any(|m| m.id == id && m.enabled)
    };
    for id in OFF_ORDER.iter().filter(|id| !pack.modules.contains(id)) {
        let rows = atlas_administration::list_modules(&mut *c).await?;
        if now_on(&rows, id) {
            atlas_administration::set_module(&mut *c, actor, id, false).await?;
        }
    }
    for id in OFF_ORDER
        .iter()
        .rev()
        .filter(|id| pack.modules.contains(id))
    {
        let rows = atlas_administration::list_modules(&mut *c).await?;
        if !now_on(&rows, id) {
            atlas_administration::set_module(&mut *c, actor, id, true).await?;
        }
    }
    Ok(())
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SetupItem {
    pub key: String,
    pub label: String,
    pub done: bool,
    /// Where in the app to do it.
    pub href: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SetupStatus {
    /// The wizard has been run.
    pub applied: bool,
    /// No company exists yet: the wizard is the way forward.
    pub needs_company: bool,
    /// Every item that applies to the modules switched on is done.
    pub complete: bool,
    pub items: Vec<SetupItem>,
}

/// The checklist, computed from the organisation's data on every call (nothing is stored, so it cannot drift).
/// Items of a module that is switched off are left out.
pub async fn status(c: &mut PgConnection) -> Result<SetupStatus, ApiError> {
    let off: Vec<String> =
        sqlx::query_scalar("SELECT module_id FROM tenant_modules WHERE NOT enabled")
            .fetch_all(&mut *c)
            .await?;
    let company = flag(c, "SELECT EXISTS (SELECT 1 FROM companies)").await?;
    let chart = flag(c, "SELECT EXISTS (SELECT 1 FROM accounts)").await?;
    let period = flag(c, "SELECT EXISTS (SELECT 1 FROM fiscal_periods)").await?;
    let invited = flag(
        c,
        "SELECT (SELECT count(*) FROM users) > 1 OR EXISTS (SELECT 1 FROM invitations)",
    )
    .await?;
    let products = flag(c, "SELECT EXISTS (SELECT 1 FROM products)").await?;
    let stock = flag(c, "SELECT EXISTS (SELECT 1 FROM stock_movements)").await?;
    let document = flag(
        c,
        "SELECT EXISTS (SELECT 1 FROM purchase_orders) OR EXISTS (SELECT 1 FROM sales_orders) OR EXISTS (SELECT 1 FROM journal_entries)",
    )
    .await?;
    let applied = flag(c, "SELECT EXISTS (SELECT 1 FROM tenant_setup)").await?;

    let all = [
        (None, "company", "Create your company", company, "/setup"),
        (
            Some("finance"),
            "chart",
            "Set up the chart of accounts",
            chart,
            "/accounts",
        ),
        (
            Some("finance"),
            "period",
            "Open a fiscal period",
            period,
            "/fiscal-periods",
        ),
        (None, "users", "Invite your team", invited, "/users"),
        (None, "products", "Add your products", products, "/products"),
        (
            Some("inventory"),
            "opening_stock",
            "Enter opening stock",
            stock,
            "/stock",
        ),
        (
            None,
            "first_document",
            "Post your first document",
            document,
            "/",
        ),
    ];
    let items: Vec<SetupItem> = all
        .into_iter()
        .filter(|(module, ..)| module.is_none_or(|m| !off.iter().any(|o| o == m)))
        .map(|(_, key, label, done, href)| SetupItem {
            key: key.into(),
            label: label.into(),
            done,
            href: href.into(),
        })
        .collect();
    Ok(SetupStatus {
        applied,
        needs_company: !company,
        complete: items.iter().all(|i| i.done),
        items,
    })
}

async fn flag(c: &mut PgConnection, sql: &'static str) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar(sql).fetch_one(c).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn periods_cover_the_fiscal_year_containing_today() {
        let d = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let p = year_periods(d(2026, 2, 10), 4);
        assert_eq!(p.len(), 12);
        assert_eq!(p[0], ("2025-04".into(), d(2025, 4, 1), d(2025, 4, 30)));
        assert_eq!(p[11].2, d(2026, 3, 31));
        let p = year_periods(d(2026, 2, 10), 1);
        assert_eq!((p[0].1, p[11].2), (d(2026, 1, 1), d(2026, 12, 31)));
    }
}
