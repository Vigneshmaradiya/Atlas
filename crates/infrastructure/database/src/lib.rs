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

/// `DATABASE_URL`, or one line saying what to set (for the API and the worker's startup).
pub fn url_from_env() -> Result<String, String> {
    std::env::var("DATABASE_URL").map_err(|_| {
        "DATABASE_URL is not set (the Postgres address, e.g. postgres://atlas:PASSWORD@localhost:5432/atlas)".into()
    })
}

/// `open`, with a failure that fits on one line: it says where it tried (host and port, never the password) and what to check.
pub async fn open_checked(url: &str) -> Result<PgPool, String> {
    let o = PgConnectOptions::from_str(url).map_err(|_| {
        "DATABASE_URL is not a valid address (expected postgres://user:password@host:5432/database)".to_owned()
    })?;
    open(url).await.map_err(|e| {
        format!(
            "cannot connect to the database at {}:{}: {e}. Is Postgres running, and are the user, password and database name in DATABASE_URL right?",
            o.get_host(),
            o.get_port()
        )
    })
}

/// Opens the pool; it does not touch the schema (see `migrate` and `pending`).
/// Pool: `ATLAS_DB_MAX_CONNECTIONS` (10), `ATLAS_DB_ACQUIRE_TIMEOUT_SECS` (5, how long a request waits for a free
/// connection before failing instead of hanging), `ATLAS_DB_SLOW_MS` (500, statements slower than this are logged at WARN).
pub async fn open(url: &str) -> Result<PgPool, sqlx::Error> {
    let options = PgConnectOptions::from_str(url)?.log_slow_statements(
        log::LevelFilter::Warn,
        Duration::from_millis(env_u64("ATLAS_DB_SLOW_MS", 500)),
    );
    PgPoolOptions::new()
        .max_connections(env_u64("ATLAS_DB_MAX_CONNECTIONS", 10).max(1) as u32)
        .acquire_timeout(Duration::from_secs(
            env_u64("ATLAS_DB_ACQUIRE_TIMEOUT_SECS", 5).max(1),
        ))
        .connect_with(options)
        .await
}

/// `ATLAS_AUTO_MIGRATE` (default true): whether starting the API applies pending migrations itself (ADR 0027).
pub fn auto_migrate() -> bool {
    !matches!(
        std::env::var("ATLAS_AUTO_MIGRATE")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str(),
        "false" | "0" | "no" | "off"
    )
}

/// The newest migration version this binary ships, for the readiness check.
pub fn latest_migration() -> i64 {
    migrator().iter().map(|m| m.version).max().unwrap_or(0)
}

/// The oldest schema (migration number) an install must be at to upgrade to this binary: `database/migrations/.baseline`.
/// Migrations after it follow the expand/contract rules (docs/operations/upgrades.md).
pub fn min_schema_supported() -> i64 {
    include_str!("../../../../database/migrations/.baseline")
        .trim()
        .parse()
        .expect("database/migrations/.baseline holds one number")
}

fn migrator() -> &'static sqlx::migrate::Migrator {
    static M: sqlx::migrate::Migrator = sqlx::migrate!("../../../database/migrations");
    &M
}

/// One migration `migrate` applied, with how long it took (the time sqlx recorded for it).
#[derive(Debug, Clone)]
pub struct Applied {
    pub version: i64,
    pub description: String,
    pub millis: i64,
}

/// Read-only check of the database against the migrations this binary embeds. Returns the (version, name) pairs still to apply, or a
/// plain sentence saying why this binary must not run: the database is newer than the binary (a downgrade), an applied
/// migration was edited, or one is recorded as half-applied. sqlx re-checks the first two under its lock when it runs.
pub async fn pending(pool: &PgPool) -> Result<Vec<(i64, String)>, String> {
    let exists: bool = sqlx::query_scalar("SELECT to_regclass('_sqlx_migrations') IS NOT NULL")
        .fetch_one(pool)
        .await
        .map_err(|e| format!("cannot read the database: {e}"))?;
    let applied: Vec<(i64, Vec<u8>, bool)> = if exists {
        sqlx::query_as("SELECT version, checksum, success FROM _sqlx_migrations ORDER BY version")
            .fetch_all(pool)
            .await
            .map_err(|e| format!("cannot read _sqlx_migrations: {e}"))?
    } else {
        vec![]
    };
    let newest = applied.last().map(|a| a.0).unwrap_or(0);
    for (version, checksum, success) in &applied {
        if !success {
            return Err(format!("migration {version:04} is recorded as failed half-way. Restore the pre-upgrade backup (atlas upgrade --rollback) before starting any version"));
        }
        match migrator().iter().find(|m| m.version == *version) {
            None => {
                return Err(format!(
                    "the database has migration {version:04}, which this version of Atlas ({}) does not know: the database (schema {newest:04}) is newer than this program. \
                     Atlas never reverses migrations, so a downgrade is refused. Run a version at least as new as the database, \
                     or restore a backup taken before the newer version ran",
                    env!("CARGO_PKG_VERSION"),
                ))
            }
            Some(m) if m.checksum.as_ref() != checksum.as_slice() => {
                return Err(format!("migration {version:04} ({}) was edited after it was applied: its file no longer matches what the database recorded. Applied migrations must never change; put the change in a new migration", m.description))
            }
            _ => {}
        }
    }
    Ok(migrator()
        .iter()
        .filter(|m| !applied.iter().any(|a| a.0 == m.version))
        .map(|m| (m.version, m.description.to_string()))
        .collect())
}

/// Applies pending migrations and reports each with its time. sqlx holds a Postgres advisory lock for the whole run (a
/// second caller waits, then finds nothing left to do) and runs each migration in its own transaction, so a failing
/// one leaves nothing behind while earlier ones stay applied. A caller that waited on the lock reports the migrations
/// the other caller applied, since both saw them as pending.
pub async fn migrate(pool: &PgPool) -> Result<Vec<Applied>, Box<dyn std::error::Error>> {
    let todo = pending(pool).await?;
    migrator().run(pool).await?;
    let rows: Vec<(i64, String, i64)> = sqlx::query_as(
        "SELECT version, description, execution_time / 1000000 FROM _sqlx_migrations WHERE version = ANY($1) ORDER BY version",
    )
    .bind(todo.iter().map(|t| t.0).collect::<Vec<_>>())
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(version, description, millis)| Applied {
            version,
            description,
            millis,
        })
        .collect())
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

    #[test]
    fn every_migration_runs_in_a_transaction() {
        // A failed migration leaves nothing applied only because sqlx wraps each one in a transaction (ADR 0027).
        assert!(migrator().iter().all(|m| !m.no_tx));
        assert!(min_schema_supported() <= latest_migration());
    }

    #[sqlx::test(migrations = "../../../database/migrations")]
    async fn current_database_has_nothing_pending(pool: PgPool) {
        assert!(pending(&pool).await.unwrap().is_empty());
        assert!(migrate(&pool).await.unwrap().is_empty());
    }

    #[sqlx::test(migrations = "../../../database/migrations")]
    async fn a_newer_database_is_refused_as_a_downgrade(pool: PgPool) {
        sqlx::query("INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) VALUES (999999, 'from the future', true, '\\x00', 1)")
            .execute(&pool).await.unwrap();
        let why = pending(&pool).await.unwrap_err();
        assert!(why.contains("999999") && why.contains("downgrade"), "{why}");
        assert!(migrate(&pool).await.is_err());
    }

    #[sqlx::test(migrations = "../../../database/migrations")]
    async fn an_edited_migration_is_refused(pool: PgPool) {
        sqlx::query("UPDATE _sqlx_migrations SET checksum = '\\x00' WHERE version = (SELECT min(version) FROM _sqlx_migrations)")
            .execute(&pool).await.unwrap();
        let why = pending(&pool).await.unwrap_err();
        assert!(why.contains("edited after it was applied"), "{why}");
        assert!(migrate(&pool).await.is_err());
    }

    #[sqlx::test(migrations = false)]
    async fn two_concurrent_migrations_end_consistent(pool: PgPool) {
        // Both callers see everything pending; the advisory lock makes one wait, then both succeed and each migration is recorded once.
        let (a, b) = tokio::join!(migrate(&pool), migrate(&pool));
        let (a, b) = (a.unwrap(), b.unwrap());
        assert!(!a.is_empty() && !b.is_empty());
        let (n, ok): (i64, i64) = sqlx::query_as(
            "SELECT count(*), count(*) FILTER (WHERE success) FROM _sqlx_migrations",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(n, migrator().iter().count() as i64);
        assert_eq!(n, ok);
        assert!(pending(&pool).await.unwrap().is_empty());
    }
}
