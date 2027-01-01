//! The hourly sweep removes expired idempotency keys of every tenant and keeps live ones.
use atlas_worker::purge_idempotency;
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrations = "../../database/migrations")]
async fn purges_expired_keys_for_all_tenants(pool: PgPool) {
    for name in ["A", "B"] {
        let t: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
            .bind(name)
            .fetch_one(&pool)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO idempotency_keys (tenant_id, scope, key, request, expires_at)
             VALUES ($1, 's', 'old', '{}', now() - interval '1 hour'), ($1, 's', 'new', '{}', now() + interval '1 hour')",
        )
        .bind(t)
        .execute(&pool)
        .await
        .unwrap();
    }
    assert_eq!(purge_idempotency(&pool).await.unwrap(), 2);
    let left: Vec<String> = sqlx::query_scalar("SELECT key FROM idempotency_keys")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(left, ["new", "new"]);
}

#[sqlx::test(migrations = "../../database/migrations")]
async fn a_deleted_organisation_is_skipped_by_the_sweeps_and_its_queued_work_stops(pool: PgPool) {
    let mut ids = Vec::new();
    for name in ["Live", "Gone"] {
        let t: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
            .bind(name)
            .fetch_one(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO idempotency_keys (tenant_id, scope, key, request, expires_at) VALUES ($1, 's', 'old', '{}', now() - interval '1 hour')")
            .bind(t)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO outbox_events (tenant_id, event_type, aggregate_type, aggregate_id) VALUES ($1, 'x', 'x', gen_random_uuid())")
            .bind(t)
            .execute(&pool)
            .await
            .unwrap();
        ids.push(t);
    }
    let mut tx = atlas_database::begin_tenant(&pool, ids[1]).await.unwrap();
    sqlx::query("SELECT organisation_delete()")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // Only the live organisation is purged; the deleted one's rows are left alone.
    assert_eq!(purge_idempotency(&pool).await.unwrap(), 1);
    let kept: Vec<Uuid> = sqlx::query_scalar("SELECT tenant_id FROM idempotency_keys")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(kept, [ids[1]]);
    // Nothing queued for the deleted organisation is left to publish; the live one's event still is.
    let unpublished: Vec<Uuid> =
        sqlx::query_scalar("SELECT tenant_id FROM outbox_events WHERE published_at IS NULL")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(unpublished, [ids[0]]);
    // The due-notification sweep runs for the live organisation only and does not fail on the deleted one.
    atlas_worker::sweep_due(&pool, chrono::Utc::now().date_naive())
        .await
        .unwrap();
}
