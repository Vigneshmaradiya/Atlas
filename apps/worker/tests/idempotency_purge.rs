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
