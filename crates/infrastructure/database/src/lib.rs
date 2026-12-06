use sqlx::{postgres::PgPoolOptions, PgPool};

/// Connects to Postgres and applies pending migrations from `database/migrations`.
pub async fn connect(url: &str) -> Result<PgPool, sqlx::Error> {
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(url)
        .await?;
    sqlx::migrate!("../../../database/migrations")
        .run(&pool)
        .await?;
    Ok(pool)
}

/// Starts a transaction scoped to one tenant. Every tenant-scoped request must go through this:
/// it drops to the non-owner `atlas_app` role (so RLS applies) and sets the tenant for the
/// policies. `SET LOCAL` ends with the transaction, so the setting can't leak between requests.
pub async fn begin_tenant(
    pool: &PgPool,
    tenant_id: uuid::Uuid,
) -> Result<sqlx::Transaction<'static, sqlx::Postgres>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET LOCAL ROLE atlas_app")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SELECT set_config('app.tenant_id', $1, true)")
        .bind(tenant_id.to_string())
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    async fn tenant_with_company(pool: &PgPool, name: &str) -> (Uuid, Uuid) {
        let t: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
            .bind(name)
            .fetch_one(pool)
            .await
            .unwrap();
        let c: Uuid = sqlx::query_scalar(
            "INSERT INTO companies (tenant_id, name) VALUES ($1, $2) RETURNING id",
        )
        .bind(t)
        .bind(format!("{name} Co"))
        .fetch_one(pool)
        .await
        .unwrap();
        (t, c)
    }

    #[sqlx::test(migrations = "../../../database/migrations")]
    async fn tenant_cannot_see_or_touch_another_tenants_rows(pool: PgPool) {
        let (a, a_co) = tenant_with_company(&pool, "A").await;
        let (b, b_co) = tenant_with_company(&pool, "B").await;

        let mut tx = begin_tenant(&pool, a).await.unwrap();
        // Reads: only A's company, only A's tenant row.
        let seen: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM companies")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
        assert_eq!(seen, vec![a_co]);
        let tenants: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM tenants")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
        assert_eq!(tenants, vec![a]);
        // Updates of B's row match nothing.
        let n = sqlx::query("UPDATE companies SET name = 'hacked' WHERE id = $1")
            .bind(b_co)
            .execute(&mut *tx)
            .await
            .unwrap()
            .rows_affected();
        assert_eq!(n, 0);
        // Inserting a row for B is rejected by the policy's WITH CHECK.
        let err = sqlx::query("INSERT INTO companies (tenant_id, name) VALUES ($1, 'x')")
            .bind(b)
            .execute(&mut *tx)
            .await;
        assert!(err.is_err());
        drop(tx);

        // The setting died with the transaction: a plain connection is the owner role again.
        let name: String = sqlx::query_scalar("SELECT name FROM companies WHERE id = $1")
            .bind(b_co)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(name, "B Co");
    }

    #[sqlx::test(migrations = "../../../database/migrations")]
    async fn unset_tenant_sees_nothing(pool: PgPool) {
        tenant_with_company(&pool, "A").await;
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("SET LOCAL ROLE atlas_app")
            .execute(&mut *tx)
            .await
            .unwrap();
        let n: i64 = sqlx::query_scalar("SELECT count(*) FROM companies")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(n, 0);
    }
}
