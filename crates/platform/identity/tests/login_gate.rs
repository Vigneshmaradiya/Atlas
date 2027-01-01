//! Regression tests for the per-email sign-in gate (ADR 0047).
//! Run: `cargo test -p atlas-identity --test login_gate` (needs DATABASE_URL, like the other sqlx tests).
use atlas_identity::native::{
    hash_password, login_with_code, ClientCtx, LoginRequest, NativeError, Signer,
};
use sqlx::{postgres::PgPoolOptions, PgPool};
use std::{sync::Arc, time::Duration};
use uuid::Uuid;

const KEY: &[u8] = include_bytes!("fixtures/test_key.pem");
const PASSWORD: &str = "correct horse battery";

async fn account(pool: &PgPool, email: &str) {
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
    .bind(hash_password(PASSWORD).await.unwrap())
    .execute(pool)
    .await
    .unwrap();
}

async fn sign_in(
    pool: &PgPool,
    signer: &Signer,
    email: &str,
    password: &str,
    ip: &str,
) -> Result<(), NativeError> {
    let ctx = ClientCtx {
        ip,
        limit_by_ip: false,
        user_agent: Some("tests"),
        request_id: None,
    };
    login_with_code(
        pool,
        signer,
        LoginRequest {
            email,
            password,
            new_password: None,
            remember: false,
            organisation: None,
        },
        None,
        None,
        &ctx,
    )
    .await
    .map(|_| ())
}

/// A right password is never refused because of other right passwords in flight (they queue per email).
#[sqlx::test(migrations = "../../../database/migrations")]
async fn parallel_right_passwords_all_succeed(pool: PgPool) {
    account(&pool, "mia@acme.test").await;
    let signer = Arc::new(Signer::from_pem(KEY, "http://atlas.test").unwrap());
    let mut set = tokio::task::JoinSet::new();
    for _ in 0..10 {
        let (pool, signer) = (pool.clone(), signer.clone());
        set.spawn(async move {
            sign_in(&pool, &signer, "mia@acme.test", PASSWORD, "203.0.113.9").await
        });
    }
    let (mut ok, mut locked) = (0, 0);
    while let Some(r) = set.join_next().await {
        match r.unwrap() {
            Ok(()) => ok += 1,
            Err(NativeError::Locked) => locked += 1,
            Err(e) => panic!("unexpected error: {e}"),
        }
    }
    assert_eq!(
        locked, 0,
        "{locked} of 10 parallel sign-ins with the RIGHT password were answered 'too many attempts' ({ok} succeeded)"
    );
    let failures: i64 =
        sqlx::query_scalar("SELECT count(*) FROM login_attempts WHERE NOT succeeded")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(failures, 0);
}

/// A cancelled right-password request (client gone 1-40 ms after sending) leaves no failure row: nothing is recorded before
/// the verdict, and dropping the request rolls its transaction back.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_cancelled_right_password_sign_in_leaves_no_failure_row(pool: PgPool) {
    account(&pool, "mia@acme.test").await;
    let signer = Arc::new(Signer::from_pem(KEY, "http://atlas.test").unwrap());
    for ms in (1..=40).step_by(3) {
        let (p, s) = (pool.clone(), signer.clone());
        let h = tokio::spawn(async move {
            let _ = sign_in(&p, &s, "mia@acme.test", PASSWORD, "203.0.113.9").await;
        });
        tokio::time::sleep(Duration::from_millis(ms)).await;
        h.abort();
        let _ = h.await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    let stale: i64 = sqlx::query_scalar("SELECT count(*) FROM login_attempts WHERE NOT succeeded")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        stale, 0,
        "cancelled right-password sign-ins left {stale} failure rows"
    );
    // And the owner still signs in.
    sign_in(&pool, &signer, "mia@acme.test", PASSWORD, "203.0.113.9")
        .await
        .unwrap();
}

/// A stuck lock on one email answers that email quickly (503) and cannot starve other accounts or the pool: waiters queue in
/// this process without a connection.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_stuck_lock_on_one_email_does_not_starve_other_accounts(pool: PgPool) {
    account(&pool, "victim@acme.test").await;
    for i in 0..5 {
        account(&pool, &format!("other{i}@acme.test")).await;
    }
    // The app's own pool settings (10 connections, 5 s to get one).
    let app = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(5))
        .connect_with((*pool.connect_options()).clone())
        .await
        .unwrap();
    let signer = Arc::new(Signer::from_pem(KEY, "http://atlas.test").unwrap());
    // Something holds the victim's lock for 12 s (a slow holder; a stalled statement).
    let mut holder = pool.acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock(hashtextextended('mfa-lock:victim@acme.test', 0))")
        .execute(&mut *holder)
        .await
        .unwrap();
    let mut flood = tokio::task::JoinSet::new();
    for i in 0..60 {
        let (pool, signer) = (app.clone(), signer.clone());
        flood.spawn(async move {
            sign_in(
                &pool,
                &signer,
                "victim@acme.test",
                &format!("wrong {i}"),
                "203.0.113.9",
            )
            .await
        });
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mut others = tokio::task::JoinSet::new();
    for i in 0..5 {
        let (pool, signer) = (app.clone(), signer.clone());
        others.spawn(async move {
            sign_in(
                &pool,
                &signer,
                &format!("other{i}@acme.test"),
                PASSWORD,
                "198.51.100.7",
            )
            .await
        });
    }
    // The pool itself still answers at once (what /health needs).
    let t = std::time::Instant::now();
    sqlx::query("SELECT 1").execute(&app).await.unwrap();
    assert!(
        t.elapsed() < Duration::from_secs(1),
        "pool starved: {:?}",
        t.elapsed()
    );
    let mut failed = vec![];
    while let Some(r) = others.join_next().await {
        if let Err(e) = r.unwrap() {
            failed.push(e.to_string());
        }
    }
    drop(holder);
    flood.abort_all();
    assert!(
        failed.is_empty(),
        "sign-ins of other accounts failed while one email's lock was held: {failed:?}"
    );
}

/// Sign-in (password and code) shares one budget of 5 and one lock key (the email): a mixed burst never evaluates more than 5.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_mixed_burst_of_wrong_passwords_and_codes_never_evaluates_more_than_five(pool: PgPool) {
    use atlas_ai::Vault;
    account(&pool, "mia@acme.test").await;
    let (tenant, user): (Uuid, Uuid) =
        sqlx::query_as("SELECT tenant_id, id FROM users WHERE email = 'mia@acme.test'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let vault = Arc::new(Vault::from_hex(&"ab".repeat(32)).unwrap());
    let sealed = vault
        .seal(tenant, "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP")
        .unwrap();
    sqlx::query("INSERT INTO user_mfa (tenant_id, user_id, secret_sealed, enabled) VALUES ($1, $2, $3, true)")
        .bind(tenant).bind(user).bind(sealed).execute(&pool).await.unwrap();
    let signer = Arc::new(Signer::from_pem(KEY, "http://atlas.test").unwrap());
    let mut worst = 0;
    for _ in 0..25 {
        sqlx::query("DELETE FROM login_attempts")
            .execute(&pool)
            .await
            .unwrap();
        let mut set = tokio::task::JoinSet::new();
        for i in 0..60u32 {
            let (pool, signer, vault) = (pool.clone(), signer.clone(), vault.clone());
            set.spawn(async move {
                let ctx = ClientCtx {
                    ip: "203.0.113.9",
                    limit_by_ip: false,
                    user_agent: None,
                    request_id: None,
                };
                let (password, code) = if i % 2 == 0 {
                    (
                        PASSWORD.to_string(),
                        Some(format!("{:06}", 100_000 + i * 7919)),
                    )
                } else {
                    (format!("wrong {i}"), None)
                };
                login_with_code(
                    &pool,
                    &signer,
                    LoginRequest {
                        email: "mia@acme.test",
                        password: &password,
                        new_password: None,
                        remember: false,
                        organisation: None,
                    },
                    code.as_deref(),
                    Some(&vault),
                    &ctx,
                )
                .await
                .map(|_| ())
            });
        }
        let mut evaluated = 0;
        while let Some(r) = set.join_next().await {
            if let Err(NativeError::InvalidCredentials) = r.unwrap() {
                evaluated += 1;
            }
        }
        worst = worst.max(evaluated);
    }
    assert!(
        worst <= 5,
        "a mixed burst evaluated {worst} wrong guesses; the shared budget is 5"
    );
}
