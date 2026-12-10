//! Guided CSV import (ADR 0033). The browser parses the file and maps columns; this module replays each row through the
//! normal domain create function inside one transaction, so every rule, custom-field check and audit entry applies.
//! Each row runs in a savepoint so one bad row is reported without aborting the rest. Validate rolls everything back;
//! commit keeps it only if no row failed.
use crate::{custom_fields, customers, NewProduct, NewSupplier, NewUnitConversion};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sqlx::{Connection, PgConnection};
use std::collections::{BTreeMap, HashMap};
use std::str::FromStr;
use utoipa::ToSchema;
use uuid::Uuid;

/// Most rows one import may carry.
pub const MAX_ROWS: usize = 5000;

/// One CSV row keyed by Atlas field name.
pub type Row = BTreeMap<String, String>;

/// What the import engine needs from a kind of data. The master-data entities below implement it; other domains
/// (ledger, stock, BOMs) implement it in `atlas-data-exchange`, so the validate/commit/history flow exists once.
pub trait Importer: Copy + Send + Sync {
    fn name(&self) -> &'static str;
    /// The write permission required on top of `import.run`.
    fn permission(&self) -> &'static str;
    /// Custom-field entity name, where the entity has custom fields (ADR 0014).
    fn custom_entity(&self) -> Option<&'static str> {
        None
    }
    /// The units the engine processes, each with the 1-based number of the row it starts at. By default every row is
    /// its own unit; an importer whose rows belong together (BOM lines, journal lines) merges them here.
    fn units(&self, rows: &[Row]) -> Vec<(usize, Row)> {
        rows.iter()
            .cloned()
            .enumerate()
            .map(|(i, r)| (i + 1, r))
            .collect()
    }
    /// Natural key of a unit as shown in the report, and whether a record with it exists. A key that repeats in the
    /// file is a conflict.
    fn key_exists(
        &self,
        c: &mut PgConnection,
        row: &Row,
    ) -> impl std::future::Future<Output = Result<(String, bool), ApiError>> + Send;
    /// Writes one unit through the normal domain function.
    fn create_row(
        &self,
        c: &mut PgConnection,
        actor: &Actor<'_>,
        row: &Row,
        defs: &[custom_fields::FieldDef],
    ) -> impl std::future::Future<Output = Result<(), ApiError>> + Send;
}

impl Importer for Entity {
    fn name(&self) -> &'static str {
        Entity::name(*self)
    }
    fn permission(&self) -> &'static str {
        Entity::permission(*self)
    }
    fn custom_entity(&self) -> Option<&'static str> {
        Entity::custom_entity(*self)
    }
    async fn key_exists(
        &self,
        c: &mut PgConnection,
        row: &Row,
    ) -> Result<(String, bool), ApiError> {
        key_exists(c, *self, row).await
    }
    async fn create_row(
        &self,
        c: &mut PgConnection,
        actor: &Actor<'_>,
        row: &Row,
        defs: &[custom_fields::FieldDef],
    ) -> Result<(), ApiError> {
        create_row(c, actor, *self, row, defs).await
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entity {
    Suppliers,
    Products,
    Customers,
    UnitConversions,
}

impl Entity {
    pub fn parse(s: &str) -> Result<Self, ApiError> {
        Ok(match s {
            "suppliers" => Self::Suppliers,
            "products" => Self::Products,
            "customers" => Self::Customers,
            "unit-conversions" => Self::UnitConversions,
            _ => return Err(ApiError::NotFound("import entity")),
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Suppliers => "suppliers",
            Self::Products => "products",
            Self::Customers => "customers",
            Self::UnitConversions => "unit-conversions",
        }
    }
    /// The entity's own write permission, required on top of `import.run`.
    pub fn permission(self) -> &'static str {
        match self {
            Self::Suppliers => "supplier.write",
            Self::Customers => "customer.write",
            Self::Products | Self::UnitConversions => "product.write",
        }
    }
    /// Custom-field entity name, where the entity has custom fields (ADR 0014).
    fn custom_entity(self) -> Option<&'static str> {
        match self {
            Self::Suppliers => Some("supplier"),
            Self::Products => Some("product"),
            _ => None,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ImportRequest {
    /// One object per CSV row, keyed by Atlas field name (the browser maps columns). Custom fields use `ext.<key>`.
    pub rows: Vec<BTreeMap<String, String>>,
    /// Rows whose code already exists are skipped instead of reported as conflicts.
    #[serde(default)]
    pub skip_existing: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RowIssue {
    /// 1-based data row (the header is not counted).
    pub row: usize,
    pub code: String,
    /// `error` (a rule failed) or `conflict` (the code already exists, or repeats in the file).
    pub kind: &'static str,
    pub message: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ImportReport {
    pub entity: String,
    pub total: usize,
    /// Rows written (commit) or that would be written (validate).
    pub created: usize,
    pub skipped: usize,
    pub issues: Vec<RowIssue>,
    /// True only for a commit that wrote everything. Validate always reports false.
    pub committed: bool,
    pub import_id: Option<Uuid>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ImportRecord {
    pub id: Uuid,
    pub entity: String,
    pub status: String,
    pub total_rows: i32,
    pub created_rows: i32,
    pub skipped_rows: i32,
    pub error_rows: i32,
    pub skip_existing: bool,
    pub created_by: Uuid,
    pub created_by_email: Option<String>,
    /// ISO timestamp as rendered by Postgres.
    pub created_at: String,
}

/// Newest first, last 50.
pub async fn history(c: &mut PgConnection) -> Result<Vec<ImportRecord>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT i.id, i.entity, i.status, i.total_rows, i.created_rows, i.skipped_rows, i.error_rows, i.skip_existing,
                i.created_by, u.email AS created_by_email, i.created_at::text AS created_at
         FROM imports i JOIN users u ON u.tenant_id = i.tenant_id AND u.id = i.created_by
         ORDER BY i.created_at DESC, i.id LIMIT 50",
    )
    .fetch_all(c)
    .await?)
}

pub fn cell<'a>(row: &'a BTreeMap<String, String>, k: &str) -> Option<&'a str> {
    row.get(k).map(|v| v.trim()).filter(|v| !v.is_empty())
}

pub fn bad(m: impl Into<String>) -> ApiError {
    ApiError::Validation(m.into())
}

async fn unit_id(c: &mut PgConnection, code: Option<&str>, what: &str) -> Result<Uuid, ApiError> {
    let code = code.ok_or_else(|| bad(format!("{what} is required")))?;
    sqlx::query_scalar("SELECT id FROM units_of_measure WHERE code = $1")
        .bind(code.to_uppercase())
        .fetch_optional(c)
        .await?
        .ok_or_else(|| bad(format!("unknown unit '{code}'")))
}

/// Natural key of a row, upper-cased the way the domain stores it, and whether a record with it exists.
async fn key_exists(
    c: &mut PgConnection,
    e: Entity,
    row: &BTreeMap<String, String>,
) -> Result<(String, bool), ApiError> {
    let up = |k: &str| cell(row, k).unwrap_or("").to_uppercase();
    let (key, sql) = match e {
        Entity::Suppliers => (
            up("code"),
            "SELECT EXISTS (SELECT 1 FROM suppliers WHERE code = $1)",
        ),
        Entity::Customers => (
            up("code"),
            "SELECT EXISTS (SELECT 1 FROM customers WHERE code = $1)",
        ),
        Entity::Products => (
            up("sku"),
            "SELECT EXISTS (SELECT 1 FROM products WHERE sku = $1)",
        ),
        Entity::UnitConversions => (
            format!("{}>{}", up("from_unit_code"), up("to_unit_code")),
            "SELECT EXISTS (SELECT 1 FROM unit_conversions c
               JOIN units_of_measure f ON f.tenant_id = c.tenant_id AND f.id = c.from_uom_id
               JOIN units_of_measure t ON t.tenant_id = c.tenant_id AND t.id = c.to_uom_id
              WHERE f.code || '>' || t.code = $1)",
        ),
    };
    let x: bool = sqlx::query_scalar(sql).bind(&key).fetch_one(c).await?;
    Ok((key, x))
}

/// `ext.<key>` columns become custom-field values; a boolean field takes true/false, everything else stays text.
fn extensions(
    row: &BTreeMap<String, String>,
    defs: &[custom_fields::FieldDef],
) -> Option<Map<String, Value>> {
    let m: Map<String, Value> = row
        .iter()
        .filter_map(|(k, v)| Some((k.strip_prefix("ext.")?, v.trim())))
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| {
            let is_bool = defs.iter().any(|d| d.key == k && d.kind == "boolean");
            let val = match (is_bool, v.to_lowercase().as_str()) {
                (true, "true") => Value::Bool(true),
                (true, "false") => Value::Bool(false),
                _ => Value::String(v.to_owned()),
            };
            (k.to_owned(), val)
        })
        .collect();
    (!m.is_empty()).then_some(m)
}

async fn create_row(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    e: Entity,
    row: &BTreeMap<String, String>,
    defs: &[custom_fields::FieldDef],
) -> Result<(), ApiError> {
    let s = |k: &str| cell(row, k).unwrap_or("").to_owned();
    let o = |k: &str| cell(row, k).map(str::to_owned);
    match e {
        Entity::Suppliers => {
            crate::create_supplier(
                c,
                actor,
                NewSupplier {
                    code: s("code"),
                    name: s("name"),
                    email: o("email"),
                    phone: o("phone"),
                    extensions: extensions(row, defs),
                },
            )
            .await?;
        }
        Entity::Products => {
            let unit_id = unit_id(c, cell(row, "unit_code"), "unit_code").await?;
            crate::create_product(
                c,
                actor,
                NewProduct {
                    sku: s("sku"),
                    name: s("name"),
                    unit_id,
                    extensions: extensions(row, defs),
                },
            )
            .await?;
        }
        Entity::Customers => {
            let days = o("payment_terms_days")
                .map(|v| {
                    v.parse::<i32>()
                        .map_err(|_| bad("payment_terms_days must be a whole number"))
                })
                .transpose()?;
            let credit_limit = o("credit_limit")
                .map(|v| Decimal::from_str(&v).map_err(|_| bad("credit_limit must be a number")))
                .transpose()?;
            customers::create(
                c,
                actor,
                customers::NewCustomer {
                    code: s("code"),
                    name: s("name"),
                    email: o("email"),
                    phone: o("phone"),
                    payment_terms_days: days,
                    credit_limit,
                },
            )
            .await?;
        }
        Entity::UnitConversions => {
            let from_unit_id = unit_id(c, cell(row, "from_unit_code"), "from_unit_code").await?;
            let to_unit_id = unit_id(c, cell(row, "to_unit_code"), "to_unit_code").await?;
            let factor =
                Decimal::from_str(&s("factor")).map_err(|_| bad("factor must be a number"))?;
            crate::create_unit_conversion(
                c,
                actor,
                NewUnitConversion {
                    from_unit_id,
                    to_unit_id,
                    factor,
                },
            )
            .await?;
        }
    }
    Ok(())
}

/// Runs every row on the caller's transaction and reports. Nothing is committed here.
async fn run<I: Importer>(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    e: I,
    req: &ImportRequest,
) -> Result<(usize, usize, Vec<RowIssue>), ApiError> {
    if req.rows.is_empty() {
        return Err(bad("the file has no data rows"));
    }
    if req.rows.len() > MAX_ROWS {
        return Err(bad(format!(
            "at most {MAX_ROWS} rows per import; this file has {}",
            req.rows.len()
        )));
    }
    let defs = match Importer::custom_entity(&e) {
        Some(n) => custom_fields::list_field_defs(c, n).await?,
        None => vec![],
    };
    let (mut created, mut skipped, mut issues) = (0, 0, Vec::new());
    let mut seen: HashMap<String, usize> = HashMap::new();
    for (n, row) in &e.units(&req.rows) {
        let n = *n;
        let (key, exists) = e.key_exists(c, row).await?;
        let mut issue = |kind, message: String| {
            issues.push(RowIssue {
                row: n,
                code: key.clone(),
                kind,
                message,
            })
        };
        let first = if key.is_empty() {
            None
        } else {
            seen.insert(key.clone(), n)
        };
        if let Some(first) = first {
            issue("conflict", format!("repeats row {first} in this file"));
        } else if exists && req.skip_existing {
            skipped += 1;
        } else if exists {
            issue("conflict", "already exists".into());
        } else {
            let mut sp = c.begin().await?;
            match e.create_row(&mut sp, actor, row, &defs).await {
                Ok(()) => {
                    sp.commit().await?;
                    created += 1;
                }
                Err(ApiError::Internal(d)) => return Err(ApiError::Internal(d)),
                Err(err) => {
                    sp.rollback().await?;
                    issue("error", err.to_string());
                }
            }
        }
    }
    Ok((created, skipped, issues))
}

fn report<I: Importer>(
    e: I,
    req: &ImportRequest,
    (created, skipped, issues): (usize, usize, Vec<RowIssue>),
) -> ImportReport {
    ImportReport {
        entity: e.name().to_owned(),
        total: req.rows.len(),
        created,
        skipped,
        issues,
        committed: false,
        import_id: None,
    }
}

/// Dry run: the same rules as the commit, on a transaction the caller must roll back (just drop it).
pub async fn validate<I: Importer>(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    e: I,
    req: &ImportRequest,
) -> Result<ImportReport, ApiError> {
    Ok(report(e, req, run(c, actor, e, req).await?))
}

/// All or nothing. If any row has an issue the report says so and the caller must roll back and call
/// [`record_rejected`]; otherwise the history row and the one audit entry are added and the caller commits.
pub async fn commit<I: Importer>(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    e: I,
    req: &ImportRequest,
) -> Result<ImportReport, ApiError> {
    let mut r = report(e, req, run(c, actor, e, req).await?);
    if r.issues.is_empty() {
        let id = insert_history(c, actor, e, req, &r, "completed").await?;
        actor
            .record(
                c,
                "import.completed",
                "import",
                id,
                json!({ "entity": e.name(), "rows": r.total, "created": r.created, "skipped": r.skipped }),
            )
            .await?;
        r.committed = true;
        r.import_id = Some(id);
    }
    Ok(r)
}

/// History row for an import that wrote nothing; runs on its own transaction after the rollback.
pub async fn record_rejected<I: Importer>(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    e: I,
    req: &ImportRequest,
    r: &ImportReport,
) -> Result<Uuid, ApiError> {
    insert_history(c, actor, e, req, r, "rejected").await
}

async fn insert_history<I: Importer>(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    e: I,
    req: &ImportRequest,
    r: &ImportReport,
    status: &str,
) -> Result<Uuid, ApiError> {
    let created = if status == "rejected" { 0 } else { r.created };
    Ok(sqlx::query_scalar(
        "INSERT INTO imports (tenant_id, entity, status, total_rows, created_rows, skipped_rows, error_rows, skip_existing, created_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(e.name())
    .bind(status)
    .bind(r.total as i32)
    .bind(created as i32)
    .bind(r.skipped as i32)
    .bind(r.issues.len() as i32)
    .bind(req.skip_existing)
    .bind(actor.user_id)
    .fetch_one(c)
    .await?)
}
