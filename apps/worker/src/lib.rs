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

fn pair(event: &Event) -> Result<(Uuid, Uuid), String> {
    let get = |k: &str| {
        event.payload[k]
            .as_str()
            .and_then(|s| Uuid::parse_str(s).ok())
            .ok_or_else(|| format!("event {} has no valid {k}", event.id))
    };
    Ok((get("warehouse_id")?, get("product_id")?))
}
