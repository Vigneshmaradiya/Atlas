//! Without the server secret a key is refused, never stored in plaintext. Its own file (its own process) because it
//! removes `ATLAS_SECRETS_KEY` from the environment, which would race with the tests that need it.
use atlas_ai::*;
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use sqlx::PgPool;
use uuid::Uuid;

const KEY: &str = "sk-test-KEY-0123456789";

fn with_key(k: &str) -> SettingsInput {
    SettingsInput {
        provider: "local".into(),
        base_url: Some("http://127.0.0.1:1/v1".into()),
        model: Some("m1".into()),
        monthly_request_cap: 100,
        allow_private_endpoint: true,
        max_tokens: 256,
        user_hourly_limit: 10,
        api_key: Some(Secret(k.into())),
        ..Default::default()
    }
}

async fn save(pool: &PgPool, t: Uuid, u: Uuid, i: SettingsInput) -> Result<Settings, ApiError> {
    let mut tx = begin_tenant(pool, t).await.unwrap();
    let r = put_settings(
        &mut tx,
        &Actor {
            user_id: u,
            request_id: "t",
        },
        i,
    )
    .await;
    if r.is_ok() {
        tx.commit().await.unwrap();
    }
    r
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_key_is_not_stored_without_the_server_secret_and_never_in_plaintext(pool: PgPool) {
    let t: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ('A') RETURNING id")
        .fetch_one(&pool)
        .await
        .unwrap();
    let u: Uuid = sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', 'a') RETURNING id",
    )
    .bind(t)
    .fetch_one(&pool)
    .await
    .unwrap();
    std::env::remove_var("ATLAS_SECRETS_KEY");
    let e = save(&pool, t, u, with_key(KEY)).await.unwrap_err();
    let ApiError::Validation(m) = e else {
        panic!("expected a validation error")
    };
    assert!(m.contains("ATLAS_SECRETS_KEY") && !m.contains(KEY));
    std::env::set_var("ATLAS_SECRETS_KEY", "tooshort");
    assert!(save(&pool, t, u, with_key(KEY)).await.is_err());
    std::env::set_var(
        "ATLAS_SECRETS_KEY",
        "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff",
    );
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM ai_settings")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
    // Rubbish keys (spaces, too short) are refused too.
    for bad in ["short", "two words in it", "line\nbreak-key-123"] {
        assert!(save(&pool, t, u, with_key(bad)).await.is_err(), "{bad}");
    }
}
