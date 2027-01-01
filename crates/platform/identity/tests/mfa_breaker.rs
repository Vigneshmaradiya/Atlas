//! Breaker tests for two-step verification (ADR 0047). Each test asserts the CORRECT behaviour and fails today.
//! Run: `cargo test -p atlas-identity --test mfa_breaker` (needs DATABASE_URL, like the other sqlx tests).
use atlas_ai::Vault;
use atlas_identity::native::{
    hash_password, login_with_code, ClientCtx, LoginRequest, NativeError, Signer,
};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

const KEY: &[u8] = include_bytes!("fixtures/test_key.pem");
const PASSWORD: &str = "correct horse battery";
const EMAIL: &str = "mia@acme.test";

/// ADR 0047: "guessing six digits is limited to 5 tries per window". The limit is counted before the attempt and recorded after it,
/// so a burst of parallel guesses (the password is known, so each one reaches the code check) all pass the check.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_burst_of_parallel_wrong_codes_is_still_limited_to_five(pool: PgPool) {
    let tenant: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ('A') RETURNING id")
        .fetch_one(&pool)
        .await
        .unwrap();
    let user: Uuid = sqlx::query_scalar("INSERT INTO users (tenant_id, issuer, subject, email, display_name) VALUES ($1, 'http://atlas.test', $2, $3, 'Mia') RETURNING id")
        .bind(tenant).bind(Uuid::new_v4().to_string()).bind(EMAIL).fetch_one(&pool).await.unwrap();
    sqlx::query(
        "INSERT INTO user_credentials (tenant_id, user_id, password_hash) VALUES ($1, $2, $3)",
    )
    .bind(tenant)
    .bind(user)
    .bind(hash_password(PASSWORD).await.unwrap())
    .execute(&pool)
    .await
    .unwrap();
    // MFA is on for this person (enrolment itself is covered by the crate's own tests).
    let vault = Arc::new(Vault::from_hex(&"ab".repeat(32)).unwrap());
    let sealed = vault
        .seal(tenant, "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP")
        .unwrap();
    sqlx::query("INSERT INTO user_mfa (tenant_id, user_id, secret_sealed, enabled) VALUES ($1, $2, $3, true)")
        .bind(tenant).bind(user).bind(sealed).execute(&pool).await.unwrap();

    let signer = Arc::new(Signer::from_pem(KEY, "http://atlas.test").unwrap());
    let mut set = tokio::task::JoinSet::new();
    for i in 0..40u32 {
        let (pool, signer, vault) = (pool.clone(), signer.clone(), vault.clone());
        set.spawn(async move {
            let ctx = ClientCtx {
                ip: "203.0.113.9",
                limit_by_ip: false,
                user_agent: Some("breaker"),
                request_id: None,
            };
            // Six digits that are (almost certainly) not the code; a different guess each time.
            let code = format!("{:06}", 100_000 + i * 7919);
            login_with_code(
                &pool,
                &signer,
                LoginRequest {
                    email: EMAIL,
                    password: PASSWORD,
                    new_password: None,
                    remember: false,
                    organisation: None,
                },
                Some(&code),
                Some(&vault),
                &ctx,
            )
            .await
        });
    }
    let mut guesses_evaluated = 0;
    while let Some(r) = set.join_next().await {
        if matches!(r.unwrap(), Err(NativeError::InvalidCredentials)) {
            guesses_evaluated += 1;
        }
    }
    assert!(
        guesses_evaluated <= 5,
        "{guesses_evaluated} of 40 parallel guesses were checked; the limit is 5 failures per account"
    );
}
