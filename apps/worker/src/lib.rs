//! The outbox worker: turns events into reactions. `dispatch` is the single consumer of the outbox (one
//! `published_at` per event), so it fans out to in-process handlers. A handler error makes the whole event retry,
//! so EVERY handler must be idempotent (safe to run twice, late or out of order).
use atlas_database::begin_tenant;
use atlas_reliability::Event;
use sqlx::PgPool;
use uuid::Uuid;

/// Handles one event. Event types nobody handles succeed (they are marked published, not retried).
pub async fn dispatch(pool: &PgPool, event: Event) -> Result<(), String> {
    match event.event_type.as_str() {
        // Any stock change, or a changed reorder level: bring the alert for that pair up to date.
        "stock.moved" | "stock.recheck" => {
            let (warehouse, product) = pair(&event)?;
            // The tenant comes from the event; the work runs as the tenant-scoped app role, never as the worker role.
            let mut tx = begin_tenant(pool, event.tenant_id)
                .await
                .map_err(|e| e.to_string())?;
            atlas_inventory::recheck(&mut tx, warehouse, product)
                .await
                .map_err(|e| format!("{e:?}"))?;
            tx.commit().await.map_err(|e| e.to_string())
        }
        // A queued document e-mail: send it through the organisation's SMTP account (retried by the outbox on failure).
        "email.send" => atlas_email::deliver(pool, &event).await,
        // Public events become one pending webhook delivery per matching endpoint; sending happens in its own loop.
        t if atlas_webhooks::EVENTS.contains(&t) => {
            let mut tx = begin_tenant(pool, event.tenant_id)
                .await
                .map_err(|e| e.to_string())?;
            atlas_webhooks::fan_out(&mut tx, &event)
                .await
                .map_err(|e| format!("{e:?}"))?;
            tx.commit().await.map_err(|e| e.to_string())
        }
        _ => Ok(()),
    }
}

/// The daily-style sweep for supplier invoices that are due soon or overdue. As the worker role it can only
/// list the organisations; each one is then handled in its own tenant transaction. Safe to run as often as you like:
/// notifications carry a dedupe key. Returns how many were written.
pub async fn sweep_due(pool: &PgPool, today: chrono::NaiveDate) -> Result<u64, String> {
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("SET LOCAL ROLE atlas_worker")
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    let tenants: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM tenants WHERE deleted_at IS NULL")
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;
    let mut sent = 0;
    for t in tenants {
        let mut tx = begin_tenant(pool, t).await.map_err(|e| e.to_string())?;
        sent += atlas_finance::ap::notify_due(&mut tx, today)
            .await
            .map_err(|e| format!("{e:?}"))?;
        tx.commit().await.map_err(|e| e.to_string())?;
    }
    Ok(sent)
}

/// The opt-in daily fetch of ECB reference rates (ADR 0030). One network call for everybody, and only when some organisation has the
/// switch on and has not fetched successfully today (UTC); then each such organisation stores the rows in its own transaction.
/// A failure is recorded on each organisation's settings (visible on the Currencies page) and retried by the next sweep.
/// Returns how many organisations were updated. Safe to run as often as you like.
pub async fn fetch_rates(
    pool: &PgPool,
    today: chrono::NaiveDate,
    url: &str,
) -> Result<u32, String> {
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("SET LOCAL ROLE atlas_worker")
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    let tenants: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM tenants WHERE deleted_at IS NULL")
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;
    let mut due = Vec::new();
    for t in tenants {
        let mut tx = begin_tenant(pool, t).await.map_err(|e| e.to_string())?;
        if atlas_currency::ecb::due(&mut tx, today)
            .await
            .map_err(|e| format!("{e:?}"))?
        {
            due.push(t);
        }
        tx.commit().await.map_err(|e| e.to_string())?;
    }
    if due.is_empty() {
        return Ok(0);
    }
    // No transaction is open while the network is used.
    let got = atlas_currency::ecb::fetch(url).await;
    let mut updated = 0;
    for t in due {
        let mut tx = begin_tenant(pool, t).await.map_err(|e| e.to_string())?;
        let out = atlas_currency::ecb::apply(&mut tx, None, got.clone())
            .await
            .map_err(|e| format!("{e:?}"))?;
        tx.commit().await.map_err(|e| e.to_string())?;
        if out.status == "ok" {
            updated += 1;
        }
    }
    Ok(updated)
}

/// Deletes every tenant's expired idempotency keys (generic ones live 24 h). Tenant by tenant through `begin_tenant`,
/// because the worker role has no policy on that table. Returns how many rows went.
pub async fn purge_idempotency(pool: &PgPool) -> Result<u64, String> {
    let mut tx = pool.begin().await.map_err(|e| e.to_string())?;
    sqlx::query("SET LOCAL ROLE atlas_worker")
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    let tenants: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM tenants WHERE deleted_at IS NULL")
        .fetch_all(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
    tx.commit().await.map_err(|e| e.to_string())?;
    let mut gone = 0;
    for t in tenants {
        let mut tx = begin_tenant(pool, t).await.map_err(|e| e.to_string())?;
        gone += atlas_reliability::purge_expired(&mut tx)
            .await
            .map_err(|e| format!("{e:?}"))?;
        tx.commit().await.map_err(|e| e.to_string())?;
    }
    Ok(gone)
}

fn pair(event: &Event) -> Result<(Uuid, Uuid), String> {
    let get = |k: &str| {
        event.payload[k]
            .as_str()
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or_else(|| format!("event {} has no valid {k}", event.id))
    };
    Ok((get("warehouse_id")?, get("product_id")?))
}
