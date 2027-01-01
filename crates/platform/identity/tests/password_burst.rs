//! Regression test: the password check is limited under a parallel burst too (ADR 0047 known limit, now closed).
//! Run: `cargo test -p atlas-identity --test password_burst` (needs DATABASE_URL, like the other sqlx tests).
use atlas_identity::native::{
    hash_password, login_with_code, ClientCtx, LoginRequest, NativeError, Signer,
};
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

const KEY: &[u8] = include_bytes!("fixtures/test_key.pem");
const PASSWORD: &str = "correct horse battery";
const EMAIL: &str = "mia@acme.test";

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_burst_of_parallel_wrong_passwords_is_limited_to_five(pool: PgPool) {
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
    let signer = Arc::new(Signer::from_pem(KEY, "http://atlas.test").unwrap());
    let mut set = tokio::task::JoinSet::new();
    for i in 0..100u32 {
        let (pool, signer) = (pool.clone(), signer.clone());
        set.spawn(async move {
            let ctx = ClientCtx {
                ip: "203.0.113.9",
                limit_by_ip: false,
                user_agent: Some("breaker"),
                request_id: None,
            };
            let wrong = format!("wrong password {i}");
            login_with_code(
                &pool,
                &signer,
                LoginRequest {
                    email: EMAIL,
                    password: &wrong,
                    new_password: None,
                    remember: false,
                    organisation: None,
                },
                None,
                None,
                &ctx,
            )
            .await
        });
    }
    let mut evaluated = 0;
    while let Some(r) = set.join_next().await {
        match r.unwrap() {
            Err(NativeError::InvalidCredentials) => evaluated += 1,
            Err(NativeError::Locked | NativeError::Unavailable(_)) => {}
            Ok(_) => panic!("a wrong password signed in"),
            Err(e) => panic!("unexpected error: {e}"),
        }
    }
    assert!(
        evaluated <= 5,
        "{evaluated} of 100 parallel wrong passwords were checked; the limit is 5 failures per account"
    );
}
