//! Dashboards (ADR 0036): a named, ordered grid of saved-report tiles. The owner edits; a dashboard may be shared with one
//! role, whose members can open it. A tile runs as whoever opens it, so sharing never widens what anyone can read.
//! Each person can mark one visible dashboard as their Home dashboard.
use crate::reports::has_read;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use std::collections::HashSet;
use utoipa::ToSchema;
use uuid::Uuid;

pub const MAX_TILES: usize = 12;

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Dashboard {
    pub id: Uuid,
    pub name: String,
    /// True when the caller owns it.
    pub mine: bool,
    pub shared_role_id: Option<Uuid>,
    pub shared_role_name: Option<String>,
    pub tiles: i64,
    /// True when it is the caller's Home dashboard.
    pub is_home: bool,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Tile {
    pub report_id: Uuid,
    pub name: String,
    pub chart_type: String,
    /// A `ReportRequest`; the tile runs it as the person who opens the dashboard.
    pub definition: serde_json::Value,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DashboardDetail {
    pub dashboard: Dashboard,
    pub tiles: Vec<Tile>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DashboardInput {
    pub name: String,
    /// The one role whose members may open it; none keeps it private.
    pub shared_role_id: Option<Uuid>,
    /// Saved reports (the caller's own or shared ones), in display order, at most 12.
    pub report_ids: Vec<Uuid>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct RoleOption {
    pub id: Uuid,
    pub name: String,
}

macro_rules! select {
    ($tail:literal) => {
        concat!(
            "SELECT d.id, d.name, d.owner_id = $1 AS mine, d.shared_role_id, r.name AS shared_role_name,
    (SELECT count(*) FROM dashboard_tiles t WHERE t.dashboard_id = d.id) AS tiles,
    EXISTS (SELECT 1 FROM dashboard_pins p WHERE p.user_id = $1 AND p.dashboard_id = d.id) AS is_home, d.updated_at
    FROM dashboards d LEFT JOIN roles r ON r.id = d.shared_role_id WHERE ",
            $tail
        )
    };
}

fn writer(perms: &HashSet<String>) -> Result<(), ApiError> {
    has_read(perms)?;
    if perms.contains("report.write") {
        Ok(())
    } else {
        Err(ApiError::Forbidden)
    }
}

/// Dashboards the caller owns or that are shared with one of their roles.
pub async fn list(
    c: &mut PgConnection,
    perms: &HashSet<String>,
    user: Uuid,
) -> Result<Vec<Dashboard>, ApiError> {
    has_read(perms)?;
    Ok(sqlx::query_as(select!(
        "(d.owner_id = $1 OR d.shared_role_id IN (SELECT role_id FROM user_roles WHERE user_id = $1)) ORDER BY lower(d.name), d.name"
    ))
    .bind(user)
    .fetch_all(c)
    .await?)
}

pub async fn roles(
    c: &mut PgConnection,
    perms: &HashSet<String>,
) -> Result<Vec<RoleOption>, ApiError> {
    writer(perms)?;
    Ok(
        sqlx::query_as("SELECT id, name FROM roles ORDER BY lower(name)")
            .fetch_all(c)
            .await?,
    )
}

pub async fn get(
    c: &mut PgConnection,
    perms: &HashSet<String>,
    user: Uuid,
    id: Uuid,
) -> Result<DashboardDetail, ApiError> {
    has_read(perms)?;
    let dashboard: Dashboard = sqlx::query_as(select!(
        "d.id = $2 AND (d.owner_id = $1 OR d.shared_role_id IN (SELECT role_id FROM user_roles WHERE user_id = $1))"
    ))
        .bind(user)
        .bind(id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(ApiError::NotFound("dashboard"))?;
    let rows: Vec<(Uuid, String, String, serde_json::Value)> = sqlx::query_as(
        "SELECT r.id, r.name, r.chart_type, r.definition FROM dashboard_tiles t
         JOIN saved_reports r ON r.id = t.report_id WHERE t.dashboard_id = $1 ORDER BY t.position",
    )
    .bind(id)
    .fetch_all(c)
    .await?;
    Ok(DashboardDetail {
        dashboard,
        tiles: rows
            .into_iter()
            .map(|(report_id, name, chart_type, definition)| Tile {
                report_id,
                name,
                chart_type,
                definition,
            })
            .collect(),
    })
}

fn conflict(e: sqlx::Error) -> ApiError {
    match e.as_database_error().and_then(|d| d.code()).as_deref() {
        Some("23505") => ApiError::Conflict("you already have a dashboard with that name".into()),
        _ => e.into(),
    }
}

fn check_name(name: &str) -> Result<&str, ApiError> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > 80 {
        return Err(ApiError::Validation(
            "name must be 1 to 80 characters".into(),
        ));
    }
    Ok(n)
}

/// Reports the caller may put on a dashboard: their own and shared ones.
async fn check_reports(c: &mut PgConnection, user: Uuid, ids: &[Uuid]) -> Result<(), ApiError> {
    let uniq: HashSet<_> = ids.iter().collect();
    if uniq.len() != ids.len() || ids.len() > MAX_TILES {
        return Err(ApiError::Validation(format!(
            "choose up to {MAX_TILES} different reports"
        )));
    }
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM saved_reports WHERE id = ANY($1) AND (owner_id = $2 OR shared)",
    )
    .bind(ids)
    .bind(user)
    .fetch_one(c)
    .await?;
    if n as usize != ids.len() {
        return Err(ApiError::NotFound("saved report"));
    }
    Ok(())
}

async fn check_role(c: &mut PgConnection, role: Option<Uuid>) -> Result<(), ApiError> {
    if let Some(r) = role {
        let ok: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM roles WHERE id = $1)")
            .bind(r)
            .fetch_one(c)
            .await?;
        if !ok {
            return Err(ApiError::Validation("unknown role".into()));
        }
    }
    Ok(())
}

/// Creates a dashboard, or replaces name, sharing and tiles of one of the caller's own.
pub async fn save(
    c: &mut PgConnection,
    a: &Actor<'_>,
    perms: &HashSet<String>,
    id: Option<Uuid>,
    i: DashboardInput,
) -> Result<DashboardDetail, ApiError> {
    writer(perms)?;
    let name = check_name(&i.name)?.to_string();
    check_reports(c, a.user_id, &i.report_ids).await?;
    check_role(c, i.shared_role_id).await?;
    let new_id: Uuid = match id {
        None => sqlx::query_scalar(
            "INSERT INTO dashboards (tenant_id, owner_id, name, shared_role_id)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3) RETURNING id",
        )
        .bind(a.user_id)
        .bind(&name)
        .bind(i.shared_role_id),
        Some(id) => sqlx::query_scalar(
            "UPDATE dashboards SET name = $3, shared_role_id = $4, updated_at = now()
             WHERE id = $1 AND owner_id = $2 RETURNING id",
        )
        .bind(id)
        .bind(a.user_id)
        .bind(&name)
        .bind(i.shared_role_id),
    }
    .fetch_optional(&mut *c)
    .await
    .map_err(conflict)?
    .ok_or(ApiError::NotFound("dashboard"))?;
    sqlx::query("DELETE FROM dashboard_tiles WHERE dashboard_id = $1")
        .bind(new_id)
        .execute(&mut *c)
        .await?;
    for (pos, rid) in i.report_ids.iter().enumerate() {
        sqlx::query(
            "INSERT INTO dashboard_tiles (tenant_id, dashboard_id, report_id, position)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3)",
        )
        .bind(new_id)
        .bind(rid)
        .bind(pos as i32)
        .execute(&mut *c)
        .await?;
    }
    a.record(
        c,
        if id.is_some() { "dashboard.update" } else { "dashboard.create" },
        "dashboard",
        new_id,
        serde_json::json!({ "name": name, "shared_role_id": i.shared_role_id, "tiles": i.report_ids.len() }),
    )
    .await?;
    get(c, perms, a.user_id, new_id).await
}

/// Appends one saved report to one of the caller's own dashboards (a no-op when it is already a tile).
pub async fn add_tile(
    c: &mut PgConnection,
    a: &Actor<'_>,
    perms: &HashSet<String>,
    id: Uuid,
    report_id: Uuid,
) -> Result<DashboardDetail, ApiError> {
    writer(perms)?;
    let owned: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM dashboards WHERE id = $1 AND owner_id = $2 FOR UPDATE")
            .bind(id)
            .bind(a.user_id)
            .fetch_optional(&mut *c)
            .await?;
    owned.ok_or(ApiError::NotFound("dashboard"))?;
    check_reports(c, a.user_id, &[report_id]).await?;
    let (n, next): (i64, i32) = sqlx::query_as(
        "SELECT count(*), COALESCE(max(position) + 1, 0) FROM dashboard_tiles WHERE dashboard_id = $1",
    )
    .bind(id)
    .fetch_one(&mut *c)
    .await?;
    let present: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM dashboard_tiles WHERE dashboard_id = $1 AND report_id = $2)",
    )
    .bind(id)
    .bind(report_id)
    .fetch_one(&mut *c)
    .await?;
    if !present {
        if n as usize >= MAX_TILES {
            return Err(ApiError::Validation(format!(
                "a dashboard has at most {MAX_TILES} tiles"
            )));
        }
        sqlx::query(
            "INSERT INTO dashboard_tiles (tenant_id, dashboard_id, report_id, position)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3)",
        )
        .bind(id)
        .bind(report_id)
        .bind(next)
        .execute(&mut *c)
        .await?;
        a.record(
            c,
            "dashboard.update",
            "dashboard",
            id,
            serde_json::json!({ "added_report": report_id }),
        )
        .await?;
    }
    get(c, perms, a.user_id, id).await
}

/// Deletes one of the caller's own dashboards; someone else's is "not found".
pub async fn delete(
    c: &mut PgConnection,
    a: &Actor<'_>,
    perms: &HashSet<String>,
    id: Uuid,
) -> Result<(), ApiError> {
    writer(perms)?;
    let gone: Option<(String,)> =
        sqlx::query_as("DELETE FROM dashboards WHERE id = $1 AND owner_id = $2 RETURNING name")
            .bind(id)
            .bind(a.user_id)
            .fetch_optional(&mut *c)
            .await?;
    let (name,) = gone.ok_or(ApiError::NotFound("dashboard"))?;
    a.record(
        c,
        "dashboard.delete",
        "dashboard",
        id,
        serde_json::json!({ "name": name }),
    )
    .await?;
    Ok(())
}

/// Sets (or clears) the caller's Home dashboard; it must be one they can see.
pub async fn set_home(
    c: &mut PgConnection,
    perms: &HashSet<String>,
    user: Uuid,
    id: Uuid,
    on: bool,
) -> Result<(), ApiError> {
    has_read(perms)?;
    if on {
        sqlx::query_scalar::<_, Uuid>(
            "SELECT d.id FROM dashboards d WHERE d.id = $2
             AND (d.owner_id = $1 OR d.shared_role_id IN (SELECT role_id FROM user_roles WHERE user_id = $1))",
        )
            .bind(user)
            .bind(id)
            .fetch_optional(&mut *c)
            .await?
            .ok_or(ApiError::NotFound("dashboard"))?;
        sqlx::query(
            "INSERT INTO dashboard_pins (tenant_id, user_id, dashboard_id)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2)
             ON CONFLICT (tenant_id, user_id) DO UPDATE SET dashboard_id = $2",
        )
        .bind(user)
        .bind(id)
        .execute(c)
        .await?;
    } else {
        sqlx::query("DELETE FROM dashboard_pins WHERE user_id = $1 AND dashboard_id = $2")
            .bind(user)
            .bind(id)
            .execute(c)
            .await?;
    }
    Ok(())
}

/// The caller's Home dashboard, if it is still visible to them (a role change can hide it).
pub async fn home(
    c: &mut PgConnection,
    perms: &HashSet<String>,
    user: Uuid,
) -> Result<Option<DashboardDetail>, ApiError> {
    has_read(perms)?;
    let id: Option<Uuid> =
        sqlx::query_scalar("SELECT dashboard_id FROM dashboard_pins WHERE user_id = $1")
            .bind(user)
            .fetch_optional(&mut *c)
            .await?;
    match id {
        None => Ok(None),
        Some(id) => match get(c, perms, user, id).await {
            Ok(d) => Ok(Some(d)),
            Err(ApiError::NotFound(_)) => Ok(None),
            Err(e) => Err(e),
        },
    }
}
