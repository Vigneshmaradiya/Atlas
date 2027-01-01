//! Breaker test (second attack) for two-step verification (ADR 0047): the advisory-lock fix covers sign-in only, so the same
//! parallel burst still passes the limit check on `disable` (new code in this PR; the ADR lists it as a known limit).
//! A stolen session is exactly who guesses at `disable`, so "5 wrong codes per window" should hold there too.
//! Run: `cargo test -p atlas-identity --test mfa_disable_breaker` (needs DATABASE_URL). Asserts the CORRECT behaviour; fails today.
use atlas_ai::Vault;
use atlas_identity::native::{mfa_disable, ClientCtx, NativeError};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_burst_of_parallel_wrong_codes_at_disable_is_limited_to_five(pool: PgPool) {
    let tenant: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ('A') RETURNING id")
        .fetch_one(&pool)
        .await
        .unwrap();
    let user: Uuid = sqlx::query_scalar("INSERT INTO users (tenant_id, issuer, subject, email, display_name) VALUES ($1, 'http://atlas.test', $2, 'mia@acme.test', 'Mia') RETURNING id")
        .bind(tenant).bind(Uuid::new_v4().to_string()).fetch_one(&pool).await.unwrap();
    let vault = Arc::new(Vault::from_hex(&"ab".repeat(32)).unwrap());
    let sealed = vault
        .seal(tenant, "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP")
        .unwrap();
    sqlx::query("INSERT INTO user_mfa (tenant_id, user_id, secret_sealed, enabled) VALUES ($1, $2, $3, true)")
        .bind(tenant).bind(user).bind(sealed).execute(&pool).await.unwrap();

    let mut set = tokio::task::JoinSet::new();
    for i in 0..100u32 {
        let (pool, vault) = (pool.clone(), vault.clone());
        set.spawn(async move {
            let ctx = ClientCtx {
                ip: "203.0.113.9",
                limit_by_ip: false,
                user_agent: Some("breaker"),
                request_id: None,
            };
            let code = format!("{:06}", 100_000 + i * 7919);
            mfa_disable(&pool, &vault, tenant, user, &code, &ctx).await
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
        "{evaluated} of 100 parallel guesses at disable were checked; the limit is 5 failures per account"
    );
}
