//! Notifications centre (ADR 0039). Domain code calls [`notify`] or [`notify_holders`] explicitly, on the transaction of
//! the event it describes, so the notification commits or rolls back with it. There are no hidden triggers. Every read
//! and update takes the recipient's `user_id`: a user can only ever see and mark their own.
use atlas_errors::ApiError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

/// What to tell a recipient. `kind` is one of the values the table allows (`approval_requested`, `document_approved`,
/// `document_rejected`, `low_stock`, `production_shortage`, `invoice_due`, `invoice_overdue`).
pub struct Note<'a> {
    pub kind: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    /// An in-app path such as `/purchase-orders/<id>`.
    pub link: &'a str,
    pub source_type: &'a str,
    pub source_id: Uuid,
    /// With a key, the same (user, key) is stored only once; for sweeps that may run again.
    pub dedupe_key: Option<&'a str>,
}

/// Tells one user. Returns false when a notification with the same dedupe key already exists.
pub async fn notify(c: &mut PgConnection, user_id: Uuid, n: &Note<'_>) -> Result<bool, ApiError> {
    let done = sqlx::query(
        "INSERT INTO notifications (tenant_id, user_id, kind, title, body, link, source_type, source_id, dedupe_key)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8)
         ON CONFLICT (tenant_id, user_id, dedupe_key) WHERE dedupe_key IS NOT NULL DO NOTHING",
    )
    .bind(user_id)
    .bind(n.kind)
    .bind(n.title)
    .bind(n.body)
    .bind(n.link)
    .bind(n.source_type)
    .bind(n.source_id)
    .bind(n.dedupe_key)
    .execute(c)
    .await?;
    Ok(done.rows_affected() > 0)
}

/// Tells every active user holding `permission` (optionally through one particular role), except `exclude`. Permissions
/// are stored as explicit rows per role (the admin role holds one row per code), so a plain match on the code is complete.
pub async fn notify_holders(
    c: &mut PgConnection,
    permission: &str,
    role: Option<Uuid>,
    exclude: &[Uuid],
    n: &Note<'_>,
) -> Result<u64, ApiError> {
    let ids = holders(c, permission, role, exclude).await?;
    notify_each(c, &ids, n).await
}

/// Active users holding `permission`, optionally through `role`, without `exclude`.
pub async fn holders(
    c: &mut PgConnection,
    permission: &str,
    role: Option<Uuid>,
    exclude: &[Uuid],
) -> Result<Vec<Uuid>, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT DISTINCT u.id FROM users u
         JOIN user_roles ur ON ur.tenant_id = u.tenant_id AND ur.user_id = u.id
         JOIN role_permissions rp ON rp.tenant_id = ur.tenant_id AND rp.role_id = ur.role_id
         WHERE u.active AND rp.permission_code = $1 AND ($2::uuid IS NULL OR ur.role_id = $2) AND NOT (u.id = ANY($3))",
    )
    .bind(permission)
    .bind(role)
    .bind(exclude)
    .fetch_all(c)
    .await?)
}

/// Tells each of `users` (the same text to all); returns how many were new.
pub async fn notify_each(
    c: &mut PgConnection,
    users: &[Uuid],
    n: &Note<'_>,
) -> Result<u64, ApiError> {
    // One statement for all recipients (it used to be one per user: 450 approvers meant 450 round trips per purchase order).
    let done = sqlx::query(
        "INSERT INTO notifications (tenant_id, user_id, kind, title, body, link, source_type, source_id, dedupe_key)
         SELECT NULLIF(current_setting('app.tenant_id', true), '')::uuid, u, $2, $3, $4, $5, $6, $7, $8 FROM (SELECT DISTINCT unnest($1::uuid[]) AS u) x
         ON CONFLICT (tenant_id, user_id, dedupe_key) WHERE dedupe_key IS NOT NULL DO NOTHING",
    )
    .bind(users)
    .bind(n.kind)
    .bind(n.title)
    .bind(n.body)
    .bind(n.link)
    .bind(n.source_type)
    .bind(n.source_id)
    .bind(n.dedupe_key)
    .execute(c)
    .await?;
    Ok(done.rows_affected())
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Notification {
    pub id: Uuid,
    pub kind: String,
    pub title: String,
    pub body: String,
    pub link: Option<String>,
    pub source_type: Option<String>,
    pub source_id: Option<Uuid>,
    pub read_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListParams {
    /// Only unread ones.
    pub unread: Option<bool>,
    /// 1-100, default 20.
    pub limit: Option<i64>,
    /// Default 0.
    pub offset: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Page {
    pub items: Vec<Notification>,
    /// Matching the filter, ignoring paging.
    pub total: i64,
    /// Unread, whatever the filter.
    pub unread: i64,
}

/// The caller's notifications, newest first.
pub async fn list(c: &mut PgConnection, user_id: Uuid, p: &ListParams) -> Result<Page, ApiError> {
    let limit = p.limit.unwrap_or(20);
    let offset = p.offset.unwrap_or(0);
    if !(1..=100).contains(&limit) || offset < 0 {
        return Err(ApiError::Validation(
            "limit must be 1-100 and offset 0 or more".into(),
        ));
    }
    let only_unread = p.unread.unwrap_or(false);
    let items = sqlx::query_as(
        "SELECT id, kind, title, body, link, source_type, source_id, read_at, created_at FROM notifications
         WHERE user_id = $1 AND (NOT $2 OR read_at IS NULL)
         ORDER BY created_at DESC, id LIMIT $3 OFFSET $4",
    )
    .bind(user_id)
    .bind(only_unread)
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *c)
    .await?;
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE user_id = $1 AND (NOT $2 OR read_at IS NULL)",
    )
    .bind(user_id)
    .bind(only_unread)
    .fetch_one(&mut *c)
    .await?;
    Ok(Page {
        items,
        total,
        unread: unread_count(c, user_id).await?,
    })
}

pub async fn unread_count(c: &mut PgConnection, user_id: Uuid) -> Result<i64, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE user_id = $1 AND read_at IS NULL",
    )
    .bind(user_id)
    .fetch_one(c)
    .await?)
}

/// Marks one of the caller's notifications read. Someone else's (or a missing one) is a 404, so ids cannot be probed.
pub async fn mark_read(c: &mut PgConnection, user_id: Uuid, id: Uuid) -> Result<(), ApiError> {
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM notifications WHERE id = $1 AND user_id = $2)",
    )
    .bind(id)
    .bind(user_id)
    .fetch_one(&mut *c)
    .await?;
    if !exists {
        return Err(ApiError::NotFound("notification"));
    }
    sqlx::query(
        "UPDATE notifications SET read_at = now() WHERE id = $1 AND user_id = $2 AND read_at IS NULL",
    )
    .bind(id)
    .bind(user_id)
    .execute(c)
    .await?;
    Ok(())
}

/// Marks all of the caller's unread notifications read; returns how many.
pub async fn mark_all_read(c: &mut PgConnection, user_id: Uuid) -> Result<u64, ApiError> {
    Ok(sqlx::query(
        "UPDATE notifications SET read_at = now() WHERE user_id = $1 AND read_at IS NULL",
    )
    .bind(user_id)
    .execute(c)
    .await?
    .rows_affected())
}
