//! Custom fields (ADR 0014, step 1): per-organisation field definitions and the validation of the values stored in a row's
//! `extensions` object. Callers pass a connection already inside a tenant transaction.
use atlas_audit::Actor;
use atlas_errors::ApiError;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::PgConnection;
use std::str::FromStr;
use utoipa::ToSchema;
use uuid::Uuid;

pub const ENTITIES: [&str; 4] = [
    "supplier",
    "product",
    "purchase_order",
    "purchase_order_line",
];
const KINDS: [&str; 5] = ["text", "decimal", "date", "boolean", "select"];
const DEFAULT_TEXT_LENGTH: i32 = 200;
const DEFAULT_SCALE: i32 = 2;

fn bad(msg: impl Into<String>) -> ApiError {
    ApiError::Validation(msg.into())
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct FieldDef {
    pub id: Uuid,
    /// `supplier` or `product`.
    pub entity: String,
    /// Lower-case letters, digits and `_`; the name of the value inside `extensions`. Cannot change.
    pub key: String,
    pub label: String,
    /// `text`, `decimal`, `date`, `boolean` or `select`. Cannot change.
    pub kind: String,
    /// Applies when a record is created; existing records are never made invalid.
    pub required: bool,
    /// Allowed values of a `select` field.
    #[sqlx(json)]
    pub options: Vec<String>,
    /// Longest `text` value.
    pub max_length: Option<i32>,
    /// Decimal places a `decimal` value may have.
    pub scale: Option<i32>,
    pub position: i32,
    pub active: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct NewFieldDef {
    pub entity: String,
    pub key: String,
    pub label: String,
    pub kind: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub options: Vec<String>,
    pub max_length: Option<i32>,
    pub scale: Option<i32>,
    pub position: Option<i32>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct FieldDefPatch {
    pub label: Option<String>,
    pub required: Option<bool>,
    /// Replaces the allowed values. A value still stored on a record cannot be removed.
    pub options: Option<Vec<String>>,
    pub max_length: Option<i32>,
    pub scale: Option<i32>,
    pub position: Option<i32>,
    /// A deactivated field keeps its stored values but takes no new ones.
    pub active: Option<bool>,
}

pub async fn list_field_defs(
    c: &mut PgConnection,
    entity: &str,
) -> Result<Vec<FieldDef>, ApiError> {
    entity_ok(entity)?;
    Ok(sqlx::query_as(concat!(
        "SELECT id, entity, key, label, kind, required, options, max_length, scale, position, active FROM custom_field_definitions",
        " WHERE entity = $1 ORDER BY position, label"
    ))
    .bind(entity)
    .fetch_all(c)
    .await?)
}

fn entity_ok(entity: &str) -> Result<(), ApiError> {
    if ENTITIES.contains(&entity) {
        Ok(())
    } else {
        Err(bad(
            "entity must be supplier, product, purchase_order or purchase_order_line",
        ))
    }
}

fn clean_options(kind: &str, raw: &[String]) -> Result<Vec<String>, ApiError> {
    if kind != "select" {
        return if raw.is_empty() {
            Ok(vec![])
        } else {
            Err(bad("only a select field has options"))
        };
    }
    let mut out: Vec<String> = Vec::new();
    for o in raw.iter().map(|o| o.trim()) {
        if o.is_empty() || o.chars().count() > 80 {
            return Err(bad("each option must be 1-80 characters"));
        }
        if !out.iter().any(|x| x == o) {
            out.push(o.to_owned());
        }
    }
    if out.is_empty() || out.len() > 50 {
        return Err(bad("a select field needs 1-50 options"));
    }
    Ok(out)
}

fn check_label(label: &str) -> Result<String, ApiError> {
    let l = label.trim();
    if l.is_empty() || l.chars().count() > 80 {
        return Err(bad("label must be 1-80 characters"));
    }
    Ok(l.to_owned())
}

fn check_key(key: &str) -> Result<(), ApiError> {
    let mut chars = key.chars();
    let ok = key.len() <= 40
        && chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if ok {
        Ok(())
    } else {
        Err(bad("key must be lower-case letters, digits and _, starting with a letter, up to 40 characters"))
    }
}

fn check_limits(kind: &str, max_length: Option<i32>, scale: Option<i32>) -> Result<(), ApiError> {
    if max_length.is_some() && kind != "text" {
        return Err(bad("max_length applies to text fields only"));
    }
    if scale.is_some() && kind != "decimal" {
        return Err(bad("scale applies to decimal fields only"));
    }
    if max_length.is_some_and(|m| !(1..=1000).contains(&m)) {
        return Err(bad("max_length must be 1-1000"));
    }
    if scale.is_some_and(|s| !(0..=6).contains(&s)) {
        return Err(bad("scale must be 0-6"));
    }
    Ok(())
}

pub async fn create_field_def(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: NewFieldDef,
) -> Result<FieldDef, ApiError> {
    entity_ok(&input.entity)?;
    check_key(&input.key)?;
    if !KINDS.contains(&input.kind.as_str()) {
        return Err(bad("kind must be text, decimal, date, boolean or select"));
    }
    let label = check_label(&input.label)?;
    check_limits(&input.kind, input.max_length, input.scale)?;
    let options = clean_options(&input.kind, &input.options)?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO custom_field_definitions (tenant_id, entity, key, label, kind, required, options, max_length, scale, position)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id",
    )
    .bind(&input.entity)
    .bind(&input.key)
    .bind(&label)
    .bind(&input.kind)
    .bind(input.required)
    .bind(serde_json::json!(options))
    .bind(input.max_length)
    .bind(input.scale)
    .bind(input.position.unwrap_or(0))
    .fetch_one(&mut *c)
    .await?;
    actor
        .record(
            c,
            "custom_field.created",
            "custom_field",
            id,
            serde_json::json!({ "entity": input.entity, "key": input.key, "kind": input.kind }),
        )
        .await?;
    get_def(c, id).await
}

async fn get_def(c: &mut PgConnection, id: Uuid) -> Result<FieldDef, ApiError> {
    sqlx::query_as(concat!(
        "SELECT id, entity, key, label, kind, required, options, max_length, scale, position, active FROM custom_field_definitions",
        " WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(c)
    .await?
    .ok_or(ApiError::NotFound("custom field"))
}

pub async fn update_field_def(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    patch: FieldDefPatch,
) -> Result<FieldDef, ApiError> {
    let cur = get_def(c, id).await?;
    let label = patch.label.as_deref().map(check_label).transpose()?;
    check_limits(&cur.kind, patch.max_length, patch.scale)?;
    let options = patch
        .options
        .as_deref()
        .map(|o| clean_options(&cur.kind, o))
        .transpose()?;
    if let Some(new) = &options {
        let removed: Vec<&String> = cur.options.iter().filter(|o| !new.contains(o)).collect();
        if !removed.is_empty() && option_in_use(c, &cur, &removed).await? {
            return Err(ApiError::Conflict(
                "an option you removed is still used by a record".into(),
            ));
        }
    }
    sqlx::query(
        "UPDATE custom_field_definitions SET label = COALESCE($2, label), required = COALESCE($3, required),
           options = COALESCE($4, options), max_length = COALESCE($5, max_length), scale = COALESCE($6, scale),
           position = COALESCE($7, position), active = COALESCE($8, active), updated_at = now()
         WHERE id = $1",
    )
    .bind(id)
    .bind(&label)
    .bind(patch.required)
    .bind(options.as_ref().map(|o| serde_json::json!(o)))
    .bind(patch.max_length)
    .bind(patch.scale)
    .bind(patch.position)
    .bind(patch.active)
    .execute(&mut *c)
    .await?;
    actor
        .record(c, "custom_field.updated", "custom_field", id, serde_json::json!({
            "key": cur.key, "label": label, "required": patch.required, "options": options, "active": patch.active }))
        .await?;
    get_def(c, id).await
}

async fn option_in_use(
    c: &mut PgConnection,
    def: &FieldDef,
    removed: &[&String],
) -> Result<bool, ApiError> {
    let removed: Vec<&str> = removed.iter().map(|s| s.as_str()).collect();
    Ok(match def.entity.as_str() {
        "supplier" => sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM suppliers WHERE extensions ->> $1 = ANY($2))",
        ),
        "purchase_order" => sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM purchase_orders WHERE extensions ->> $1 = ANY($2))",
        ),
        "purchase_order_line" => sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM purchase_order_lines WHERE extensions ->> $1 = ANY($2))",
        ),
        _ => sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM products WHERE extensions ->> $1 = ANY($2))",
        ),
    }
    .bind(&def.key)
    .bind(&removed)
    .fetch_one(c)
    .await?)
}

fn valid_date(s: &str) -> bool {
    let p: Vec<&str> = s.split('-').collect();
    if p.len() != 3
        || p[0].len() != 4
        || p[1].len() != 2
        || p[2].len() != 2
        || !s.bytes().all(|b| b == b'-' || b.is_ascii_digit())
    {
        return false;
    }
    let (y, m, d): (i32, u32, u32) = (
        p[0].parse().unwrap_or(0),
        p[1].parse().unwrap_or(0),
        p[2].parse().unwrap_or(0),
    );
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => return false,
    };
    y >= 1 && (1..=days).contains(&d)
}

/// One value against its definition. Returns the form to store.
fn check_value(def: &FieldDef, v: &Value) -> Result<Value, ApiError> {
    let l = &def.label;
    match (def.kind.as_str(), v) {
        ("text", Value::String(s)) => {
            let t = s.trim();
            let max = def.max_length.unwrap_or(DEFAULT_TEXT_LENGTH) as usize;
            if t.is_empty() || t.chars().count() > max {
                return Err(bad(format!("{l} must be 1-{max} characters")));
            }
            Ok(Value::String(t.to_owned()))
        }
        // Decimals travel as strings so no precision is lost to a float.
        ("decimal", Value::String(s)) => {
            let d = Decimal::from_str(s.trim())
                .map_err(|_| bad(format!("{l} must be a decimal number written as text")))?;
            if d.scale() as i32 > def.scale.unwrap_or(DEFAULT_SCALE) {
                return Err(bad(format!(
                    "{l} allows at most {} decimal places",
                    def.scale.unwrap_or(DEFAULT_SCALE)
                )));
            }
            Ok(Value::String(d.to_string()))
        }
        ("date", Value::String(s)) if valid_date(s.trim()) => {
            Ok(Value::String(s.trim().to_owned()))
        }
        ("date", _) => Err(bad(format!("{l} must be a date written YYYY-MM-DD"))),
        ("boolean", Value::Bool(b)) => Ok(Value::Bool(*b)),
        ("boolean", _) => Err(bad(format!("{l} must be true or false"))),
        ("select", Value::String(s)) if def.options.iter().any(|o| o == s) => {
            Ok(Value::String(s.clone()))
        }
        ("select", _) => Err(bad(format!(
            "{l} must be one of: {}",
            def.options.join(", ")
        ))),
        _ => Err(bad(format!("{l} has the wrong type of value"))),
    }
}

/// Validates the values a request sends and returns the object to store: `existing` with those values merged in key by
/// key (so a form that does not show a switched-off field never wipes its data). `null` removes a value. Required fields
/// are enforced when `existing` is `None` (creating), never on later edits.
pub async fn merge_extensions(
    c: &mut PgConnection,
    entity: &str,
    input: &Map<String, Value>,
    existing: Option<&Value>,
) -> Result<Value, ApiError> {
    let defs = list_field_defs(c, entity).await?;
    let mut out: Map<String, Value> = existing
        .and_then(|v| v.as_object())
        .cloned()
        .unwrap_or_default();
    for (key, v) in input {
        let def = defs
            .iter()
            .find(|d| &d.key == key)
            .ok_or_else(|| bad(format!("unknown custom field '{key}'")))?;
        if v.is_null() {
            if def.required && def.active && existing.is_some() {
                return Err(bad(format!(
                    "{} is required and cannot be cleared",
                    def.label
                )));
            }
            out.remove(key);
            continue;
        }
        if !def.active {
            return Err(bad(format!("{} is switched off", def.label)));
        }
        out.insert(key.clone(), check_value(def, v)?);
    }
    if existing.is_none() {
        if let Some(d) = defs
            .iter()
            .find(|d| d.active && d.required && !out.contains_key(&d.key))
        {
            return Err(bad(format!("{} is required", d.label)));
        }
    }
    Ok(Value::Object(out))
}

/// For documents that stay editable while a draft: every active required field must hold a value. Unlike `merge_extensions`
/// on create this also applies when a draft is edited (ADR 0014), so an old draft cannot be saved without a newly required value.
pub async fn check_required(
    c: &mut PgConnection,
    entity: &str,
    values: &Value,
) -> Result<(), ApiError> {
    let defs = list_field_defs(c, entity).await?;
    if let Some(d) = defs
        .iter()
        .find(|d| d.active && d.required && values.get(&d.key).is_none())
    {
        return Err(bad(format!("{} is required", d.label)));
    }
    Ok(())
}
