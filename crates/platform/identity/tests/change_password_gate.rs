//! Regression tests for change-password under parallel calls (one connection per call, shared per-email guard).
//! Run: `cargo test -p atlas-identity --test change_password_gate` (needs DATABASE_URL, like the other sqlx tests).
use atlas_identity::native::{change_password, hash_password, ClientCtx, NativeError};
use sqlx::{postgres::PgPoolOptions, PgPool};
use std::time::Duration;
use uuid::Uuid;

async fn user(pool: &PgPool, email: &str) -> (Uuid, Uuid) {
    let tenant: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(email)
        .fetch_one(pool)
        .await
        .unwrap();
    let user: Uuid = sqlx::query_scalar("INSERT INTO users (tenant_id, issuer, subject, email, display_name) VALUES ($1, 'http://atlas.test', $2, $3, 'Mia') RETURNING id")
        .bind(tenant).bind(Uuid::new_v4().to_string()).bind(email).fetch_one(pool).await.unwrap();
    sqlx::query(
        "INSERT INTO user_credentials (tenant_id, user_id, password_hash) VALUES ($1, $2, $3)",
    )
    .bind(tenant)
    .bind(user)
    .bind(hash_password("correct horse battery").await.unwrap())
    .execute(pool)
    .await
    .unwrap();
    (tenant, user)
}

fn ctx() -> ClientCtx<'static> {
    ClientCtx {
        ip: "203.0.113.9",
        limit_by_ip: false,
        user_agent: None,
        request_id: None,
    }
}

/// 30 parallel calls from one signed-in user neither deadlock the pool of 10 nor fail with a database error.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn parallel_change_passwords_do_not_deadlock_the_pool(pool: PgPool) {
    let (tenant, u) = user(&pool, "mia@acme.test").await;
    let app = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(3))
        .connect_with((*pool.connect_options()).clone())
        .await
        .unwrap();
    let mut set = tokio::task::JoinSet::new();
    for i in 0..30 {
        let app = app.clone();
        set.spawn(async move {
            change_password(
                &app,
                tenant,
                u,
                &format!("wrong {i}"),
                "Another good pass 9",
                None,
                &ctx(),
            )
            .await
        });
    }
    let mut db_errors = 0;
    while let Some(r) = set.join_next().await {
        if let Err(NativeError::Db(_)) = r.unwrap() {
            db_errors += 1;
        }
    }
    assert_eq!(
        db_errors, 0,
        "{db_errors} of 30 parallel change-password calls failed with a pool/database error"
    );
}

/// 9 parallel wrong current passwords: at most 5 are evaluated.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_burst_of_wrong_current_passwords_is_limited_to_five(pool: PgPool) {
    let (tenant, u) = user(&pool, "mia@acme.test").await;
    let app = PgPoolOptions::new()
        .max_connections(20)
        .connect_with((*pool.connect_options()).clone())
        .await
        .unwrap();
    let mut set = tokio::task::JoinSet::new();
    for i in 0..9 {
        let app = app.clone();
        set.spawn(async move {
            change_password(
                &app,
                tenant,
                u,
                &format!("wrong {i}"),
                "Another good pass 9",
                None,
                &ctx(),
            )
            .await
        });
    }
    let mut evaluated = 0;
    while let Some(r) = set.join_next().await {
        if let Err(NativeError::InvalidCredentials) = r.unwrap() {
            evaluated += 1;
        }
    }
    assert!(evaluated <= 5, "{evaluated} parallel wrong current passwords were evaluated; the limit is 5 failures per account");
}
