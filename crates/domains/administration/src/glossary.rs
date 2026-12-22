//! Company glossary (ADR 0037): one markdown document per organisation, kept as append-only versions. Reading needs
//! `glossary.read`, saving `glossary.write` (checked here). Ask Atlas receives the current text as context.
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use std::collections::HashSet;
use utoipa::ToSchema;
use uuid::Uuid;

pub const MAX_CHARS: usize = 20_000;

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct GlossaryVersion {
    /// 0 means nothing has been written yet (the body is empty).
    pub version: i32,
    pub body: String,
    pub note: Option<String>,
    pub author: Option<String>,
    pub created_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct GlossaryHistoryItem {
    pub version: i32,
    pub note: Option<String>,
    pub author: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct GlossaryInput {
    /// Markdown, at most 20000 characters.
    pub body: String,
    /// What changed, at most 200 characters.
    pub note: Option<String>,
    /// The version the editor started from; a newer one makes the save a conflict (409).
    pub base_version: i32,
}

fn need(perms: &HashSet<String>, p: &str) -> Result<(), ApiError> {
    if perms.contains(p) {
        Ok(())
    } else {
        Err(ApiError::Forbidden)
    }
}

macro_rules! sel {
    ($tail:literal) => {
        concat!(
            "SELECT g.version, g.body, g.note, COALESCE(u.display_name, u.email) AS author, g.created_at
    FROM glossary_versions g LEFT JOIN users u ON u.id = g.created_by ",
            $tail
        )
    };
}

/// The text Ask Atlas sees, without a permission check (the caller already holds `ai.use`).
pub async fn current_body(c: &mut PgConnection) -> Result<String, ApiError> {
    Ok(
        sqlx::query_scalar("SELECT body FROM glossary_versions ORDER BY version DESC LIMIT 1")
            .fetch_optional(c)
            .await?
            .unwrap_or_default(),
    )
}

pub async fn current(
    c: &mut PgConnection,
    perms: &HashSet<String>,
) -> Result<GlossaryVersion, ApiError> {
    need(perms, "glossary.read")?;
    Ok(sqlx::query_as(sel!("ORDER BY g.version DESC LIMIT 1"))
        .fetch_optional(c)
        .await?
        .unwrap_or(GlossaryVersion {
            version: 0,
            body: String::new(),
            note: None,
            author: None,
            created_at: None,
        }))
}

pub async fn version(
    c: &mut PgConnection,
    perms: &HashSet<String>,
    n: i32,
) -> Result<GlossaryVersion, ApiError> {
    need(perms, "glossary.read")?;
    sqlx::query_as(sel!("WHERE g.version = $1"))
        .bind(n)
        .fetch_optional(c)
        .await?
        .ok_or(ApiError::NotFound("glossary version"))
}

pub async fn history(
    c: &mut PgConnection,
    perms: &HashSet<String>,
) -> Result<Vec<GlossaryHistoryItem>, ApiError> {
    need(perms, "glossary.read")?;
    Ok(sqlx::query_as(
        "SELECT g.version, g.note, COALESCE(u.display_name, u.email) AS author, g.created_at
         FROM glossary_versions g LEFT JOIN users u ON u.id = g.created_by ORDER BY g.version DESC",
    )
    .fetch_all(c)
    .await?)
}

/// Saves a new version. A stale `base_version` is a 409; a racing save loses on the primary key (also 409).
pub async fn save(
    c: &mut PgConnection,
    a: &Actor<'_>,
    perms: &HashSet<String>,
    i: GlossaryInput,
) -> Result<GlossaryVersion, ApiError> {
    need(perms, "glossary.write")?;
    if i.body.chars().count() > MAX_CHARS {
        return Err(ApiError::Validation(format!(
            "the glossary is at most {MAX_CHARS} characters"
        )));
    }
    let note = i.note.as_deref().map(str::trim).filter(|n| !n.is_empty());
    if note.is_some_and(|n| n.chars().count() > 200) {
        return Err(ApiError::Validation(
            "the note is at most 200 characters".into(),
        ));
    }
    let latest: i32 = sqlx::query_scalar("SELECT COALESCE(max(version), 0) FROM glossary_versions")
        .fetch_one(&mut *c)
        .await?;
    if latest != i.base_version {
        return Err(ApiError::Conflict(
            "someone saved a newer version; reload the glossary and apply your change again".into(),
        ));
    }
    if latest > 0 && current_body(c).await? == i.body {
        return Err(ApiError::Validation("nothing changed".into()));
    }
    let n = latest + 1;
    sqlx::query(
        "INSERT INTO glossary_versions (tenant_id, version, body, note, created_by)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4)",
    )
    .bind(n)
    .bind(&i.body)
    .bind(note)
    .bind(a.user_id)
    .execute(&mut *c)
    .await
    .map_err(
        |e| match e.as_database_error().and_then(|d| d.code()).as_deref() {
            Some("23505") => {
                ApiError::Conflict("someone saved a newer version; reload and try again".into())
            }
            _ => e.into(),
        },
    )?;
    a.record(
        c,
        "glossary.save",
        "glossary",
        Uuid::nil(),
        serde_json::json!({ "version": n, "note": note, "chars": i.body.chars().count() }),
    )
    .await?;
    version(c, perms, n).await
}
