//! Regression tests for the per-account guard around second-factor guesses (ADR 0047): confirm is limited under parallel guesses,
//! and a held lock gives a clean, quick `Unavailable` while other accounts are unaffected.
//! Run: `cargo test -p atlas-identity --test mfa_guard` (needs DATABASE_URL).
use atlas_ai::Vault;
use atlas_identity::native::{mfa_confirm, mfa_disable, ClientCtx, NativeError};
use sqlx::PgPool;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use uuid::Uuid;

fn ctx() -> ClientCtx<'static> {
    ClientCtx {
        ip: "203.0.113.9",
        limit_by_ip: false,
        user_agent: Some("guard"),
        request_id: None,
    }
}

/// A user whose MFA row holds a sealed secret; `enabled` says whether it is confirmed.
async fn user_with_mfa(pool: &PgPool, vault: &Vault, email: &str, enabled: bool) -> (Uuid, Uuid) {
    let tenant: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(email)
        .fetch_one(pool)
        .await
        .unwrap();
    let user: Uuid = sqlx::query_scalar("INSERT INTO users (tenant_id, issuer, subject, email, display_name) VALUES ($1, 'http://atlas.test', $2, $3, 'Mia') RETURNING id")
        .bind(tenant).bind(Uuid::new_v4().to_string()).bind(email).fetch_one(pool).await.unwrap();
    let sealed = vault
        .seal(tenant, "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP")
        .unwrap();
    sqlx::query(
        "INSERT INTO user_mfa (tenant_id, user_id, secret_sealed, enabled) VALUES ($1, $2, $3, $4)",
    )
    .bind(tenant)
    .bind(user)
    .bind(sealed)
    .bind(enabled)
    .execute(pool)
    .await
    .unwrap();
    (tenant, user)
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_burst_of_parallel_wrong_codes_at_confirm_is_limited_to_five(pool: PgPool) {
    let vault = Arc::new(Vault::from_hex(&"ab".repeat(32)).unwrap());
    let (tenant, user) = user_with_mfa(&pool, &vault, "a@acme.test", false).await;
    let mut set = tokio::task::JoinSet::new();
    for i in 0..100u32 {
        let (pool, vault) = (pool.clone(), vault.clone());
        set.spawn(async move {
            mfa_confirm(
                &pool,
                &vault,
                tenant,
                user,
                &format!("{:06}", 100_000 + i * 7919),
                None,
                &ctx(),
            )
            .await
        });
    }
    let mut evaluated = 0;
    while let Some(r) = set.join_next().await {
        if matches!(r.unwrap(), Err(NativeError::InvalidCredentials)) {
            evaluated += 1;
        }
    }
    assert!(
        evaluated <= 5,
        "{evaluated} of 100 parallel guesses at confirm were checked; the limit is 5"
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_held_lock_gives_a_clean_error_quickly_and_other_accounts_are_unaffected(pool: PgPool) {
    let vault = Vault::from_hex(&"ab".repeat(32)).unwrap();
    let (t1, u1) = user_with_mfa(&pool, &vault, "a@acme.test", true).await;
    let (t2, u2) = user_with_mfa(&pool, &vault, "b@acme.test", true).await;
    // A stuck holder: another connection keeps the first account's lock for the whole test.
    let mut holder = pool.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind("mfa-lock:a@acme.test".to_string())
        .execute(&mut *holder)
        .await
        .unwrap();
    let started = Instant::now();
    let r = mfa_disable(&pool, &vault, t1, u1, "000000", &ctx()).await;
    assert!(matches!(r, Err(NativeError::Unavailable(_))), "got {r:?}");
    assert!(
        started.elapsed() < Duration::from_secs(8),
        "waited {:?}",
        started.elapsed()
    );
    // Another account is not blocked (its wrong code is simply wrong).
    let r = mfa_disable(&pool, &vault, t2, u2, "000000", &ctx()).await;
    assert!(
        matches!(r, Err(NativeError::InvalidCredentials)),
        "got {r:?}"
    );
    holder.rollback().await.unwrap();
}
