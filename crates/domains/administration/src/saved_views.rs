//! Saved grid views (ADR 0026): per-person column and sort choices for a list. A view belongs to its user; every query
//! filters on the caller's id, so nobody reads or changes another person's views.
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct SavedView {
    pub id: Uuid,
    pub grid_key: String,
    pub name: String,
    /// Opaque to the server: the grid decides what it stores (at most 4000 characters of JSON).
    pub state: serde_json::Value,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SavedViewInput {
    /// Lowercase letters, digits and dashes, such as `purchase-orders`.
    pub grid_key: String,
    pub name: String,
    pub state: serde_json::Value,
}

pub async fn list(
    c: &mut PgConnection,
    user: Uuid,
    grid_key: &str,
) -> Result<Vec<SavedView>, ApiError> {
    Ok(sqlx::query_as(
        "SELECT id, grid_key, name, state, updated_at FROM saved_views WHERE user_id = $1 AND grid_key = $2 ORDER BY lower(name), name",
    )
    .bind(user)
    .bind(grid_key)
    .fetch_all(c)
    .await?)
}

/// Creates the view, or replaces the state of the caller's view with the same name on that grid.
pub async fn save(
    c: &mut PgConnection,
    a: &Actor<'_>,
    i: SavedViewInput,
) -> Result<SavedView, ApiError> {
    let name = i.name.trim();
    let key_ok = !i.grid_key.is_empty()
        && i.grid_key.len() <= 60
        && !i.grid_key.starts_with('-')
        && i.grid_key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if !key_ok {
        return Err(ApiError::Validation(
            "grid_key must be lowercase letters, digits and dashes".into(),
        ));
    }
    if name.is_empty() || name.chars().count() > 60 {
        return Err(ApiError::Validation(
            "name must be 1 to 60 characters".into(),
        ));
    }
    if !i.state.is_object() || i.state.to_string().len() > 4000 {
        return Err(ApiError::Validation(
            "state must be a JSON object of at most 4000 characters".into(),
        ));
    }
    let v: SavedView = sqlx::query_as(
        "INSERT INTO saved_views (tenant_id, user_id, grid_key, name, state)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4)
         ON CONFLICT (tenant_id, user_id, grid_key, name) DO UPDATE SET state = EXCLUDED.state, updated_at = now()
         RETURNING id, grid_key, name, state, updated_at",
    )
    .bind(a.user_id)
    .bind(&i.grid_key)
    .bind(name)
    .bind(&i.state)
    .fetch_one(&mut *c)
    .await?;
    a.record(
        c,
        "saved_view.save",
        "saved_view",
        v.id,
        serde_json::json!({ "grid_key": v.grid_key, "name": v.name }),
    )
    .await?;
    Ok(v)
}

/// Deletes one of the caller's views; another person's view is "not found", never revealed.
pub async fn delete(c: &mut PgConnection, a: &Actor<'_>, id: Uuid) -> Result<(), ApiError> {
    let gone: Option<(String, String)> = sqlx::query_as(
        "DELETE FROM saved_views WHERE id = $1 AND user_id = $2 RETURNING grid_key, name",
    )
    .bind(id)
    .bind(a.user_id)
    .fetch_optional(&mut *c)
    .await?;
    let (grid_key, name) = gone.ok_or(ApiError::NotFound("saved view"))?;
    a.record(
        c,
        "saved_view.delete",
        "saved_view",
        id,
        serde_json::json!({ "grid_key": grid_key, "name": name }),
    )
    .await?;
    Ok(())
}
