//! Two small building blocks for writes that must be safe to retry and must tell other parts of the
//! system what happened: idempotency keys and the transactional outbox. Both run on the caller's
//! tenant transaction, so they commit or roll back together with the business change.
use atlas_errors::ApiError;
use serde_json::Value;
use sqlx::{PgConnection, PgPool, Row};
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

/// One outbox event as a consumer sees it. `id` is the consumer's dedupe key: delivery is at-least-once, so
/// the same event can arrive twice (crash after the consumer acted, before the commit). `schema_version`
/// says which payload shape this is.
#[derive(Debug, Clone)]
pub struct Event {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub event_type: String,
    pub aggregate_type: String,
    pub aggregate_id: Uuid,
    pub schema_version: i32,
    pub payload: Value,
}

/// What one `drain` call did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Drained {
    pub published: u32,
    pub failed: u32,
}

/// Delivers up to `batch` unpublished events, oldest first, to `handler`. Run it from a worker loop.
///
/// Each event is claimed with `FOR UPDATE SKIP LOCKED` in its own transaction, so several workers can run
/// at once without taking the same event, and a crash releases the claim. `Ok` marks the event published in
/// that same transaction; `Err` records the message and counts an attempt. An event that has failed
/// `max_attempts` times is left alone (inspect `last_error`) so one bad event cannot block the rest.
/// Order is by creation time per claim, but with several workers, or after a retry, events of one aggregate
/// can be delivered out of order: consumers must tolerate that.
pub async fn drain<F, Fut>(
    pool: &PgPool,
    batch: u32,
    max_attempts: i32,
    handler: F,
) -> Result<Drained, ApiError>
where
    F: Fn(Event) -> Fut,
    Fut: std::future::Future<Output = Result<(), String>>,
{
    drain_after(pool, batch, max_attempts, |_| 0, handler).await
}

/// Like [`drain`], but a failed event waits `retry_after(n)` seconds after its n-th failure before it is offered again
/// (`available_at`), so an outage of something external is not burnt through in seconds. `drain` retries on the next call.
pub async fn drain_after<F, Fut>(
    pool: &PgPool,
    batch: u32,
    max_attempts: i32,
    retry_after: impl Fn(i32) -> i64,
    handler: F,
) -> Result<Drained, ApiError>
where
    F: Fn(Event) -> Fut,
    Fut: std::future::Future<Output = Result<(), String>>,
{
    let mut done = Drained::default();
    // Failed in this call: not retried until the next call, so a bad event does not burn its attempts at once.
    let mut skip: Vec<Uuid> = Vec::new();
    for _ in 0..batch {
        let mut tx = pool.begin().await?;
        // The worker role sees every tenant's events (policy `worker_all`) and can touch nothing else.
        sqlx::query("SET LOCAL ROLE atlas_worker")
            .execute(&mut *tx)
            .await?;
        let Some(row) = sqlx::query(
            "SELECT id, tenant_id, event_type, aggregate_type, aggregate_id, schema_version, payload, attempts
               FROM outbox_events
              WHERE published_at IS NULL AND attempts < $1 AND id <> ALL($2) AND available_at <= now()
              ORDER BY created_at, id
              LIMIT 1
                FOR UPDATE SKIP LOCKED",
        )
        .bind(max_attempts)
        .bind(&skip)
        .fetch_optional(&mut *tx)
        .await?
        else {
            break;
        };
        let event = Event {
            id: row.try_get("id")?,
            tenant_id: row.try_get("tenant_id")?,
            event_type: row.try_get("event_type")?,
            aggregate_type: row.try_get("aggregate_type")?,
            aggregate_id: row.try_get("aggregate_id")?,
            schema_version: row.try_get("schema_version")?,
            payload: row.try_get("payload")?,
        };
        let (id, failures): (Uuid, i32) = (event.id, row.try_get("attempts")?);
        match handler(event).await {
            Ok(()) => {
                sqlx::query("UPDATE outbox_events SET published_at = now() WHERE id = $1")
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
                done.published += 1;
            }
            Err(message) => {
                sqlx::query(
                    "UPDATE outbox_events SET attempts = attempts + 1, last_error = $2,
                            available_at = now() + make_interval(secs => $3) WHERE id = $1",
                )
                .bind(id)
                .bind(message)
                .bind(retry_after(failures + 1) as f64)
                .execute(&mut *tx)
                .await?;
                skip.push(id);
                done.failed += 1;
            }
        }
        tx.commit().await?;
    }
    Ok(done)
}
