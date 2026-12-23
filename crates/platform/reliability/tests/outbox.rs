//! The outbox worker: delivery, failure handling, concurrency, and what its database role may touch.
use atlas_reliability::{drain, Drained};
use serde_json::json;
use sqlx::PgPool;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

async fn tenant(pool: &PgPool, name: &str) -> Uuid {
    sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Inserts as the table owner (as the app would, inside a tenant transaction).
async fn event(pool: &PgPool, tenant: Uuid, kind: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO outbox_events (tenant_id, event_type, aggregate_type, aggregate_id, payload)
         VALUES ($1, $2, 'thing', gen_random_uuid(), $3) RETURNING id",
    )
    .bind(tenant)
    .bind(kind)
    .bind(json!({"n": kind}))
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn pending(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM outbox_events WHERE published_at IS NULL")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn delivers_every_tenants_events_once_in_order(pool: PgPool) {
    let (a, b) = (tenant(&pool, "A").await, tenant(&pool, "B").await);
    for (t, k) in [(a, "e1"), (b, "e2"), (a, "e3")] {
        event(&pool, t, k).await;
    }
    let seen = Arc::new(Mutex::new(vec![]));
    let s = seen.clone();
    let out = drain(&pool, 10, 3, move |e| {
        let s = s.clone();
        async move {
            assert_eq!(e.schema_version, 1);
            s.lock().unwrap().push((e.tenant_id, e.event_type));
            Ok(())
        }
    })
    .await
    .unwrap();
    assert_eq!(
        out,
        Drained {
            published: 3,
            failed: 0
        }
    );
    assert_eq!(
        *seen.lock().unwrap(),
        vec![(a, "e1".into()), (b, "e2".into()), (a, "e3".into())]
    );
    // Nothing is delivered twice.
    let again = drain(&pool, 10, 3, |_| async { panic!("redelivered") })
        .await
        .unwrap();
    assert_eq!(again, Drained::default());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_failing_event_is_retried_up_to_the_limit_and_does_not_block_others(pool: PgPool) {
    let t = tenant(&pool, "A").await;
    let bad = event(&pool, t, "bad").await;
    event(&pool, t, "good").await;
    let handler = |e: atlas_reliability::Event| async move {
        if e.event_type == "bad" {
            Err("boom".to_string())
        } else {
            Ok(())
        }
    };
    // First call: bad fails once, good is still delivered behind it.
    assert_eq!(
        drain(&pool, 10, 2, handler).await.unwrap(),
        Drained {
            published: 1,
            failed: 1
        }
    );
    // Second call: bad's second and last attempt.
    assert_eq!(
        drain(&pool, 10, 2, handler).await.unwrap(),
        Drained {
            published: 0,
            failed: 1
        }
    );
    // At the limit it is left alone.
    assert_eq!(
        drain(&pool, 10, 2, handler).await.unwrap(),
        Drained::default()
    );
    let (attempts, err): (i32, Option<String>) =
        sqlx::query_as("SELECT attempts, last_error FROM outbox_events WHERE id = $1")
            .bind(bad)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((attempts, err.as_deref()), (2, Some("boom")));
    assert_eq!(pending(&pool).await, 1);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn concurrent_workers_never_share_an_event(pool: PgPool) {
    let t = tenant(&pool, "A").await;
    for i in 0..20 {
        event(&pool, t, &format!("e{i}")).await;
    }
    let seen = Arc::new(Mutex::new(vec![]));
    let work = |pool: PgPool, seen: Arc<Mutex<Vec<Uuid>>>| async move {
        drain(&pool, 20, 3, move |e| {
            let seen = seen.clone();
            async move {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                seen.lock().unwrap().push(e.id);
                Ok(())
            }
        })
        .await
        .unwrap()
    };
    let (x, y) = tokio::join!(
        work(pool.clone(), seen.clone()),
        work(pool.clone(), seen.clone())
    );
    let mut ids = seen.lock().unwrap().clone();
    ids.sort();
    ids.dedup();
    assert_eq!((x.published + y.published, ids.len()), (20, 20));
    assert_eq!(pending(&pool).await, 0);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn the_worker_role_can_touch_only_delivery_state(pool: PgPool) {
    let t = tenant(&pool, "A").await;
    let id = event(&pool, t, "e").await;
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL ROLE atlas_worker")
        .execute(&mut *tx)
        .await
        .unwrap();
    // No business data.
    assert!(sqlx::query("SELECT 1 FROM companies")
        .fetch_all(&mut *tx)
        .await
        .is_err());
    tx.rollback().await.unwrap();
    // Cannot rewrite what an event says.
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL ROLE atlas_worker")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert!(
        sqlx::query("UPDATE outbox_events SET payload = '{}' WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .is_err()
    );
    tx.rollback().await.unwrap();
    // The application role still cannot read the outbox across tenants or update it.
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL ROLE atlas_app")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert!(sqlx::query("UPDATE outbox_events SET published_at = now()")
        .execute(&mut *tx)
        .await
        .is_err());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_published_event_cannot_be_reopened(pool: PgPool) {
    let t = tenant(&pool, "A").await;
    let id = event(&pool, t, "e").await;
    drain(&pool, 1, 3, |_| async { Ok(()) }).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL ROLE atlas_worker")
        .execute(&mut *tx)
        .await
        .unwrap();
    assert!(
        sqlx::query("UPDATE outbox_events SET published_at = NULL WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .is_err()
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_worker_is_not_blocked_by_another_workers_inflight_event(pool: PgPool) {
    let t = tenant(&pool, "A").await;
    event(&pool, t, "slow").await;
    event(&pool, t, "fast").await;
    let (started, release) = (
        Arc::new(tokio::sync::Notify::new()),
        Arc::new(tokio::sync::Notify::new()),
    );
    let a = {
        let (pool, started, release) = (pool.clone(), started.clone(), release.clone());
        tokio::spawn(async move {
            drain(&pool, 1, 3, move |_| {
                let (started, release) = (started.clone(), release.clone());
                async move {
                    started.notify_one();
                    release.notified().await; // holds its claim until told to finish
                    Ok(())
                }
            })
            .await
            .unwrap()
        })
    };
    started.notified().await;
    // Worker A holds the oldest event. B must get the next one without waiting for A.
    let b = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        drain(&pool, 1, 3, |e| async move {
            assert_eq!(e.event_type, "fast");
            Ok(())
        }),
    )
    .await
    .expect("worker B blocked behind worker A's claim")
    .unwrap();
    assert_eq!(b.published, 1);
    release.notify_one();
    assert_eq!(a.await.unwrap().published, 1);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_failed_event_waits_before_it_is_offered_again(pool: PgPool) {
    let t = tenant(&pool, "A").await;
    let id = event(&pool, t, "slow").await;
    let fail = |_: atlas_reliability::Event| async { Err::<(), _>("down".to_string()) };
    let first = atlas_reliability::drain_after(&pool, 10, 5, |n| 60 * i64::from(n), fail)
        .await
        .unwrap();
    assert_eq!(
        first,
        Drained {
            published: 0,
            failed: 1
        }
    );
    // Within the wait nothing is offered.
    let again =
        atlas_reliability::drain_after(&pool, 10, 5, |_| 0, |_| async { panic!("too early") })
            .await
            .unwrap();
    assert_eq!(again, Drained::default());
    // Once the wait is over it is offered, and succeeds.
    sqlx::query("UPDATE outbox_events SET available_at = now() WHERE id = $1")
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    let done = atlas_reliability::drain_after(&pool, 10, 5, |_| 0, |_| async { Ok(()) })
        .await
        .unwrap();
    assert_eq!(
        done,
        Drained {
            published: 1,
            failed: 0
        }
    );
}
