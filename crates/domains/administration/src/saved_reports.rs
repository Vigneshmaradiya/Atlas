//! Saved reports (ADR 0045): a named report definition with a chart type. The owner edits and deletes; others see it only
//! when shared. Pins are per person and put a report on that person's Home. Saves and deletes are audited.
use crate::reports::{validate, ReportRequest};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use std::collections::HashSet;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct SavedReport {
    pub id: Uuid,
    pub name: String,
    pub dataset: String,
    /// A `ReportRequest`.
    pub definition: serde_json::Value,
    /// table, bar, line or donut.
    pub chart_type: String,
    pub shared: bool,
    /// True when the caller owns it.
    pub mine: bool,
    /// True when the caller pinned it to their Home.
    pub pinned: bool,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SavedReportInput {
    pub name: String,
    pub definition: ReportRequest,
    pub chart_type: String,
    pub shared: bool,
}

macro_rules! select {
    ($tail:literal) => {
        concat!("SELECT r.id, r.name, r.dataset, r.definition, r.chart_type, r.shared, r.owner_id = $1 AS mine,
    EXISTS (SELECT 1 FROM report_pins p WHERE p.tenant_id = r.tenant_id AND p.report_id = r.id AND p.user_id = $1) AS pinned,
    r.updated_at FROM saved_reports r ", $tail)
    };
}

/// The caller's own reports and everyone's shared ones, by name.
pub async fn list(
    c: &mut PgConnection,
    perms: &HashSet<String>,
    user: Uuid,
) -> Result<Vec<SavedReport>, ApiError> {
    crate::reports::has_read(perms)?;
    Ok(sqlx::query_as(select!(
        "WHERE r.owner_id = $1 OR r.shared ORDER BY lower(r.name), r.name"
    ))
    .bind(user)
    .fetch_all(c)
    .await?)
}

fn check(perms: &HashSet<String>, i: &SavedReportInput) -> Result<(), ApiError> {
    if !perms.contains("report.write") {
        return Err(ApiError::Forbidden);
    }
    let name = i.name.trim();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(ApiError::Validation(
            "name must be 1 to 80 characters".into(),
        ));
    }
    if !["table", "bar", "line", "donut"].contains(&i.chart_type.as_str()) {
        return Err(ApiError::Validation(
            "chart_type must be table, bar, line or donut".into(),
        ));
    }
    validate(perms, &i.definition)
}

fn conflict(e: sqlx::Error) -> ApiError {
    match e.as_database_error().and_then(|d| d.code()).as_deref() {
        Some("23505") => ApiError::Conflict("you already have a report with that name".into()),
        _ => e.into(),
    }
}

/// Creates a report, or replaces one of the caller's own when `id` is given.
pub async fn save(
    c: &mut PgConnection,
    a: &Actor<'_>,
    perms: &HashSet<String>,
    id: Option<Uuid>,
    i: SavedReportInput,
) -> Result<SavedReport, ApiError> {
    check(perms, &i)?;
    let def = serde_json::to_value(&i.definition).map_err(ApiError::internal)?;
    let new_id: Uuid = match id {
        None => sqlx::query_scalar(
            "INSERT INTO saved_reports (tenant_id, owner_id, name, dataset, definition, chart_type, shared)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6) RETURNING id",
        )
        .bind(a.user_id)
        .bind(i.name.trim())
        .bind(&i.definition.dataset)
        .bind(&def)
        .bind(&i.chart_type)
        .bind(i.shared),
        // The dataset is fixed once saved; to move to another dataset, save a new report.
        Some(id) => sqlx::query_scalar(
            "UPDATE saved_reports SET name = $3, definition = $4, chart_type = $5, shared = $6, updated_at = now()
             WHERE id = $1 AND owner_id = $2 AND dataset = $7 RETURNING id",
        )
        .bind(id)
        .bind(a.user_id)
        .bind(i.name.trim())
        .bind(&def)
        .bind(&i.chart_type)
        .bind(i.shared)
        .bind(&i.definition.dataset),
    }
    .fetch_optional(&mut *c)
    .await
    .map_err(conflict)?
    .ok_or(ApiError::NotFound("saved report"))?;
    a.record(
        c,
        if id.is_some() { "report.update" } else { "report.save" },
        "saved_report",
        new_id,
        serde_json::json!({ "name": i.name.trim(), "dataset": i.definition.dataset, "shared": i.shared }),
    )
    .await?;
    Ok(sqlx::query_as(select!("WHERE r.id = $2"))
        .bind(a.user_id)
        .bind(new_id)
        .fetch_one(c)
        .await?)
}

/// Deletes one of the caller's reports (its pins go with it); someone else's is "not found".
pub async fn delete(
    c: &mut PgConnection,
    a: &Actor<'_>,
    perms: &HashSet<String>,
    id: Uuid,
) -> Result<(), ApiError> {
    if !perms.contains("report.write") {
        return Err(ApiError::Forbidden);
    }
    let gone: Option<(String,)> =
        sqlx::query_as("DELETE FROM saved_reports WHERE id = $1 AND owner_id = $2 RETURNING name")
            .bind(id)
            .bind(a.user_id)
            .fetch_optional(&mut *c)
            .await?;
    let (name,) = gone.ok_or(ApiError::NotFound("saved report"))?;
    a.record(
        c,
        "report.delete",
        "saved_report",
        id,
        serde_json::json!({ "name": name }),
    )
    .await?;
    Ok(())
}

/// Pins or unpins a report the caller can see, for the caller only.
pub async fn pin(
    c: &mut PgConnection,
    perms: &HashSet<String>,
    user: Uuid,
    id: Uuid,
    on: bool,
) -> Result<(), ApiError> {
    crate::reports::has_read(perms)?;
    if on {
        let n = sqlx::query(
            "INSERT INTO report_pins (tenant_id, user_id, report_id)
             SELECT tenant_id, $1, id FROM saved_reports WHERE id = $2 AND (owner_id = $1 OR shared)
             ON CONFLICT DO NOTHING",
        )
        .bind(user)
        .bind(id)
        .execute(&mut *c)
        .await?
        .rows_affected();
        if n == 0 && !visible(c, user, id).await? {
            return Err(ApiError::NotFound("saved report"));
        }
    } else {
        sqlx::query("DELETE FROM report_pins WHERE user_id = $1 AND report_id = $2")
            .bind(user)
            .bind(id)
            .execute(c)
            .await?;
    }
    Ok(())
}

async fn visible(c: &mut PgConnection, user: Uuid, id: Uuid) -> Result<bool, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM saved_reports WHERE id = $2 AND (owner_id = $1 OR shared))",
    )
    .bind(user)
    .bind(id)
    .fetch_one(c)
    .await?)
}
