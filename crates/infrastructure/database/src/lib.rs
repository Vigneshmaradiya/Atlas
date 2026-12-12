use sqlx::{
    postgres::{PgConnectOptions, PgPoolOptions},
    ConnectOptions, PgPool,
};
use std::{str::FromStr, sync::OnceLock, time::Duration};

fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default)
}

/// Connects to Postgres and applies pending migrations from `database/migrations`.
/// Pool: `ATLAS_DB_MAX_CONNECTIONS` (10), `ATLAS_DB_ACQUIRE_TIMEOUT_SECS` (5, how long a request waits for a free
/// connection before failing instead of hanging), `ATLAS_DB_SLOW_MS` (500, statements slower than this are logged at WARN).
pub async fn connect(url: &str) -> Result<PgPool, sqlx::Error> {
    let options = PgConnectOptions::from_str(url)?.log_slow_statements(
        log::LevelFilter::Warn,
        Duration::from_millis(env_u64("ATLAS_DB_SLOW_MS", 500)),
    );
    let pool = PgPoolOptions::new()
        .max_connections(env_u64("ATLAS_DB_MAX_CONNECTIONS", 10).max(1) as u32)
        .acquire_timeout(Duration::from_secs(
            env_u64("ATLAS_DB_ACQUIRE_TIMEOUT_SECS", 5).max(1),
        ))
        .connect_with(options)
        .await?;
    sqlx::migrate!("../../../database/migrations")
        .run(&pool)
        .await?;
    Ok(pool)
}

/// The newest migration version this binary ships, for the readiness check.
pub fn latest_migration() -> i64 {
    sqlx::migrate!("../../../database/migrations")
        .iter()
        .map(|m| m.version)
        .max()
        .unwrap_or(0)
}

/// Per-statement time limit in ms for tenant transactions (`ATLAS_DB_STATEMENT_TIMEOUT_MS`, default 15000, 0 = none).
fn statement_timeout_ms() -> u64 {
    static MS: OnceLock<u64> = OnceLock::new();
    *MS.get_or_init(|| env_u64("ATLAS_DB_STATEMENT_TIMEOUT_MS", 15_000))
}

/// Lifts the statement time limit for the rest of this transaction. Only for work that is one long, legitimate
/// transaction (bulk imports); say why at the call site.
pub async fn no_statement_timeout(c: &mut sqlx::PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query("SET LOCAL statement_timeout = 0")
        .execute(c)
        .await?;
    Ok(())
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
    // `SET` cannot take a bind parameter, `set_config` can; `true` = until the transaction ends.
    sqlx::query("SELECT set_config('statement_timeout', $1, true)")
        .bind(statement_timeout_ms().to_string())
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
