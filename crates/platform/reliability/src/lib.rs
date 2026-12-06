//! Two small building blocks for writes that must be safe to retry and must tell other parts of the
//! system what happened: idempotency keys and the transactional outbox. Both run on the caller's
//! tenant transaction, so they commit or roll back together with the business change.
use atlas_errors::ApiError;
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

/// Result of claiming an idempotency key.
#[derive(Debug, PartialEq, Eq)]
pub enum Claim {
    /// First time this key is seen: do the work, then call `complete`.
    New,
    /// The same request already succeeded: return the resource it created instead of redoing it.
    Replay(Uuid),
}

/// Claims `(scope, key)` for `request`. The insert takes a lock on the key, so two concurrent
/// requests with one key queue: the second waits for the first to commit, then sees `Replay`.
/// A rolled-back attempt leaves no key behind, so a failed request can be retried. Keys expire after
/// 7 days (`expires_at`).
pub async fn claim(
    c: &mut PgConnection,
    scope: &str,
    key: &str,
    request: &Value,
) -> Result<Claim, ApiError> {
    // A key past its retry window is forgotten, so the same key may be used again.
    sqlx::query(
        "DELETE FROM idempotency_keys WHERE scope = $1 AND key = $2 AND expires_at < now()",
    )
    .bind(scope)
    .bind(key)
    .execute(&mut *c)
    .await?;
    let inserted = sqlx::query(
        "INSERT INTO idempotency_keys (tenant_id, scope, key, request)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3)
         ON CONFLICT DO NOTHING",
    )
    .bind(scope)
    .bind(key)
    .bind(request)
    .execute(&mut *c)
    .await?
    .rows_affected();
    if inserted == 1 {
        return Ok(Claim::New);
    }
    let (stored, resource): (Value, Option<Uuid>) = sqlx::query_as(
        "SELECT request, resource_id FROM idempotency_keys WHERE scope = $1 AND key = $2",
    )
    .bind(scope)
    .bind(key)
    .fetch_one(c)
    .await?;
    if &stored != request {
        return Err(ApiError::Conflict(
            "this Idempotency-Key was already used for a different request".into(),
        ));
    }
    resource
        .map(Claim::Replay)
        .ok_or_else(|| ApiError::Internal("idempotency key without a result".into()))
}

/// Records which resource a claimed key produced.
pub async fn complete(
    c: &mut PgConnection,
    scope: &str,
    key: &str,
    resource_id: Uuid,
) -> Result<(), ApiError> {
    sqlx::query("UPDATE idempotency_keys SET resource_id = $3 WHERE scope = $1 AND key = $2")
        .bind(scope)
        .bind(key)
        .bind(resource_id)
        .execute(c)
        .await?;
    Ok(())
}

/// Writes an event to the outbox in the caller's transaction. A worker publishes it later, so
/// "the change happened" and "the event exists" can never disagree.
pub async fn enqueue(
    c: &mut PgConnection,
    event_type: &str,
    aggregate_type: &str,
    aggregate_id: Uuid,
    payload: Value,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO outbox_events (tenant_id, event_type, aggregate_type, aggregate_id, payload)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4)",
    )
    .bind(event_type)
    .bind(aggregate_type)
    .bind(aggregate_id)
    .bind(payload)
    .execute(c)
    .await?;
    Ok(())
}

/// Deletes this tenant's expired idempotency keys; returns how many. Meant for a periodic job.
pub async fn purge_expired(c: &mut PgConnection) -> Result<u64, ApiError> {
    Ok(
        sqlx::query("DELETE FROM idempotency_keys WHERE expires_at < now()")
            .execute(c)
            .await?
            .rows_affected(),
    )
}
