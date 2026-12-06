use atlas_audit::{record, Entry};
use atlas_database::begin_tenant;
use sqlx::PgPool;
use uuid::Uuid;

fn entry(entity_id: Uuid) -> Entry<'static> {
    Entry {
        actor: None,
        action: "company.created",
        entity_type: "company",
        entity_id: Some(entity_id),
        request_id: Some("req-1"),
        metadata: serde_json::json!({ "name": "X" }),
    }
}

async fn tenant(pool: &PgPool, name: &str) -> Uuid {
    sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn count(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM audit_logs")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn entry_commits_and_rolls_back_with_its_transaction(pool: PgPool) {
    let t = tenant(&pool, "A").await;

    let mut tx = begin_tenant(&pool, t).await.unwrap();
    record(&mut tx, entry(Uuid::new_v4())).await.unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(count(&pool).await, 0);

    let mut tx = begin_tenant(&pool, t).await.unwrap();
    record(&mut tx, entry(Uuid::new_v4())).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(count(&pool).await, 1);
    let stored: Uuid = sqlx::query_scalar("SELECT tenant_id FROM audit_logs")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, t);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn log_is_append_only_and_tenant_scoped(pool: PgPool) {
    let (a, b) = (tenant(&pool, "A").await, tenant(&pool, "B").await);
    for t in [a, b] {
        let mut tx = begin_tenant(&pool, t).await.unwrap();
        record(&mut tx, entry(Uuid::new_v4())).await.unwrap();
        tx.commit().await.unwrap();
    }

    // Even the owner role cannot edit or delete history.
    assert!(sqlx::query("UPDATE audit_logs SET action = 'x'")
        .execute(&pool)
        .await
        .is_err());
    assert!(sqlx::query("DELETE FROM audit_logs")
        .execute(&pool)
        .await
        .is_err());

    // A tenant sees only its own entries.
    let mut tx = begin_tenant(&pool, a).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_logs")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 1);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn outside_a_tenant_transaction_nothing_is_written(pool: PgPool) {
    tenant(&pool, "A").await;
    let mut conn = pool.acquire().await.unwrap();
    assert!(record(&mut conn, entry(Uuid::new_v4())).await.is_err()); // no tenant set: NULL tenant_id
}
