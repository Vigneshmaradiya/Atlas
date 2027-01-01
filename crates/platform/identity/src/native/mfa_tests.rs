use super::mfa::{b32_decode, hotp, now_step};
use super::*;
use atlas_ai::Vault;
use sqlx::PgPool;

const ISSUER: &str = "http://atlas.test";
const PASSWORD: &str = "correct horse battery";
const EMAIL: &str = "mia@acme.test";

fn vault() -> Vault {
    Vault::from_hex(&"ab".repeat(32)).unwrap()
}

fn ctx<'a>() -> ClientCtx<'a> {
    ClientCtx {
        ip: "10.0.0.1",
        limit_by_ip: true,
        user_agent: Some("tests"),
        request_id: Some("rid"),
    }
}

async fn seed(pool: &PgPool) -> (Uuid, Uuid) {
    let t: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ('A') RETURNING id")
        .fetch_one(pool)
        .await
        .unwrap();
    let u: Uuid = sqlx::query_scalar("INSERT INTO users (tenant_id, issuer, subject, email, display_name) VALUES ($1, $2, $3, $4, 'Test Person') RETURNING id")
        .bind(t).bind(ISSUER).bind(Uuid::new_v4().to_string()).bind(EMAIL).fetch_one(pool).await.unwrap();
    let hash = hash_password(PASSWORD).await.unwrap();
    sqlx::query(
        "INSERT INTO user_credentials (tenant_id, user_id, password_hash) VALUES ($1, $2, $3)",
    )
    .bind(t)
    .bind(u)
    .bind(hash)
    .execute(pool)
    .await
    .unwrap();
    (t, u)
}

async fn sign_in(pool: &PgPool, code: Option<&str>) -> Result<Issued> {
    let signer = Signer::from_pem(super::tokens::tests::TEST_KEY.as_bytes(), ISSUER).unwrap();
    let v = vault();
    login_with_code(
        pool,
        &signer,
        LoginRequest {
            email: EMAIL,
            password: PASSWORD,
            new_password: None,
            remember: false,
            organisation: None,
        },
        code,
        Some(&v),
        &ctx(),
    )
    .await
}

/// Enrols and confirms; returns the raw secret and the recovery codes.
async fn turn_on(pool: &PgPool, t: Uuid, u: Uuid) -> (Vec<u8>, Vec<String>) {
    let e = mfa_enrol(pool, &vault(), t, u, None).await.unwrap();
    assert!(e
        .otpauth_uri
        .starts_with("otpauth://totp/Atlas:mia%40acme.test?secret="));
    let secret = b32_decode(&e.secret).unwrap();
    let codes = mfa_confirm(
        pool,
        &vault(),
        t,
        u,
        &hotp(&secret, now_step()),
        None,
        &ctx(),
    )
    .await
    .unwrap();
    (secret, codes)
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn an_account_without_mfa_signs_in_as_before_and_a_pending_enrolment_changes_nothing(
    pool: PgPool,
) {
    let (t, u) = seed(&pool).await;
    sign_in(&pool, None).await.unwrap();
    mfa_enrol(&pool, &vault(), t, u, None).await.unwrap();
    assert!(!mfa_status(&pool, t, u).await.unwrap().enabled);
    sign_in(&pool, None).await.unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn sign_in_needs_the_code_and_a_code_works_once(pool: PgPool) {
    let (t, u) = seed(&pool).await;
    let (secret, codes) = turn_on(&pool, t, u).await;
    assert_eq!(codes.len(), 10);
    assert!(mfa_status(&pool, t, u).await.unwrap().enabled);
    // The secret is sealed at rest and enrolling again is refused.
    let stored: String =
        sqlx::query_scalar("SELECT secret_sealed FROM user_mfa WHERE user_id = $1")
            .bind(u)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(stored.starts_with("v1:"));
    assert!(matches!(
        mfa_enrol(&pool, &vault(), t, u, None).await,
        Err(NativeError::Conflict(_))
    ));

    assert!(matches!(
        sign_in(&pool, None).await,
        Err(NativeError::MfaRequired)
    ));
    assert!(matches!(
        sign_in(&pool, Some("")).await,
        Err(NativeError::MfaRequired)
    ));
    let wrong = hotp(&secret, now_step() + 5);
    assert!(matches!(
        sign_in(&pool, Some(&wrong)).await,
        Err(NativeError::InvalidCredentials)
    ));
    assert!(matches!(
        sign_in(&pool, Some("12ab")).await,
        Err(NativeError::InvalidCredentials)
    ));

    let code = hotp(&secret, now_step() + 1); // the confirmation used the current step, so the next one is still fresh
    sign_in(&pool, Some(&code)).await.unwrap();
    // The same code again is a replay, and so is an older one.
    assert!(matches!(
        sign_in(&pool, Some(&code)).await,
        Err(NativeError::InvalidCredentials)
    ));
    assert!(matches!(
        sign_in(&pool, Some(&hotp(&secret, now_step()))).await,
        Err(NativeError::InvalidCredentials)
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_recovery_code_works_once(pool: PgPool) {
    let (t, u) = seed(&pool).await;
    let (_, codes) = turn_on(&pool, t, u).await;
    sign_in(&pool, Some(&codes[0])).await.unwrap();
    assert!(matches!(
        sign_in(&pool, Some(&codes[0])).await,
        Err(NativeError::InvalidCredentials)
    ));
    sign_in(&pool, Some(&codes[1].to_uppercase()))
        .await
        .unwrap();
    assert_eq!(
        mfa_status(&pool, t, u).await.unwrap().recovery_codes_left,
        8
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn wrong_codes_are_rate_limited_even_for_the_right_one_afterwards(pool: PgPool) {
    let (t, u) = seed(&pool).await;
    let (secret, _) = turn_on(&pool, t, u).await;
    for _ in 0..5 {
        assert!(matches!(
            sign_in(&pool, Some("000000")).await,
            Err(NativeError::InvalidCredentials)
        ));
    }
    assert!(matches!(
        sign_in(&pool, Some(&hotp(&secret, now_step() + 1))).await,
        Err(NativeError::Locked)
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn confirm_with_a_wrong_code_leaves_it_off_and_disable_needs_a_current_code(pool: PgPool) {
    let (t, u) = seed(&pool).await;
    let e = mfa_enrol(&pool, &vault(), t, u, None).await.unwrap();
    let secret = b32_decode(&e.secret).unwrap();
    assert!(matches!(
        mfa_confirm(&pool, &vault(), t, u, "000000", None, &ctx()).await,
        Err(NativeError::InvalidCredentials)
    ));
    assert!(!mfa_status(&pool, t, u).await.unwrap().enabled);
    mfa_confirm(
        &pool,
        &vault(),
        t,
        u,
        &hotp(&secret, now_step()),
        None,
        &ctx(),
    )
    .await
    .unwrap();

    assert!(matches!(
        mfa_disable(&pool, &vault(), t, u, "000000", &ctx()).await,
        Err(NativeError::InvalidCredentials)
    ));
    assert!(mfa_status(&pool, t, u).await.unwrap().enabled);
    // The code that confirmed is spent: disabling needs a fresh one.
    assert!(matches!(
        mfa_disable(&pool, &vault(), t, u, &hotp(&secret, now_step()), &ctx()).await,
        Err(NativeError::InvalidCredentials)
    ));
    mfa_disable(
        &pool,
        &vault(),
        t,
        u,
        &hotp(&secret, now_step() + 1),
        &ctx(),
    )
    .await
    .unwrap();
    assert!(!mfa_status(&pool, t, u).await.unwrap().enabled);
    sign_in(&pool, None).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM user_mfa_recovery")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_user_with_mfa_cannot_sign_in_when_the_server_has_no_key(pool: PgPool) {
    let (t, u) = seed(&pool).await;
    let (secret, _) = turn_on(&pool, t, u).await;
    let signer = Signer::from_pem(super::tokens::tests::TEST_KEY.as_bytes(), ISSUER).unwrap();
    let r = login_with_code(
        &pool,
        &signer,
        LoginRequest {
            email: EMAIL,
            password: PASSWORD,
            new_password: None,
            remember: false,
            organisation: None,
        },
        Some(&hotp(&secret, now_step() + 1)),
        None,
        &ctx(),
    )
    .await;
    assert!(matches!(r, Err(NativeError::Unavailable(_))));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_recovery_code_works_without_the_server_key_but_a_totp_code_does_not(pool: PgPool) {
    let (t, u) = seed(&pool).await;
    let (secret, codes) = turn_on(&pool, t, u).await;
    let signer = Signer::from_pem(super::tokens::tests::TEST_KEY.as_bytes(), ISSUER).unwrap();
    let go = |code: String| {
        let (pool, signer) = (&pool, &signer);
        async move {
            login_with_code(
                pool,
                signer,
                LoginRequest {
                    email: EMAIL,
                    password: PASSWORD,
                    new_password: None,
                    remember: false,
                    organisation: None,
                },
                Some(&code),
                None,
                &ctx(),
            )
            .await
        }
    };
    assert!(matches!(
        go(hotp(&secret, now_step() + 1)).await,
        Err(NativeError::Unavailable(_))
    ));
    go(codes[0].clone()).await.unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn right_password_without_a_new_one_does_not_reset_the_failure_count(pool: PgPool) {
    let (t, u) = seed(&pool).await;
    turn_on(&pool, t, u).await;
    sqlx::query("UPDATE user_credentials SET must_change = true WHERE user_id = $1")
        .bind(u)
        .execute(&pool)
        .await
        .unwrap();
    let signer = Signer::from_pem(super::tokens::tests::TEST_KEY.as_bytes(), ISSUER).unwrap();
    let v = vault();
    let go = |new: Option<&'static str>, code: Option<&'static str>| {
        let (pool, signer, v) = (&pool, &signer, &v);
        async move {
            login_with_code(
                pool,
                signer,
                LoginRequest {
                    email: EMAIL,
                    password: PASSWORD,
                    new_password: new,
                    remember: false,
                    organisation: None,
                },
                code,
                Some(v),
                &ctx(),
            )
            .await
        }
    };
    for _ in 0..5 {
        assert!(matches!(
            go(None, None).await,
            Err(NativeError::PasswordChangeRequired)
        ));
        assert!(matches!(
            go(Some("another long password"), Some("000000")).await,
            Err(NativeError::InvalidCredentials)
        ));
    }
    assert!(matches!(go(None, None).await, Err(NativeError::Locked)));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn starting_enrolment_is_audited_without_the_secret(pool: PgPool) {
    let (t, u) = seed(&pool).await;
    let e = mfa_enrol(&pool, &vault(), t, u, Some("rid-9"))
        .await
        .unwrap();
    let rows: Vec<(Option<String>, serde_json::Value)> = sqlx::query_as(
        "SELECT request_id, metadata FROM audit_logs WHERE action = 'auth.mfa_enrol_started'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0.as_deref(), Some("rid-9"));
    assert!(!rows[0].1.to_string().contains(&e.secret));
}

async fn go_with(pool: &PgPool, new: Option<&str>, code: Option<&str>) -> Result<Issued> {
    let signer = Signer::from_pem(super::tokens::tests::TEST_KEY.as_bytes(), ISSUER).unwrap();
    let v = vault();
    login_with_code(
        pool,
        &signer,
        LoginRequest {
            email: EMAIL,
            password: PASSWORD,
            new_password: new,
            remember: false,
            organisation: None,
        },
        code,
        Some(&v),
        &ctx(),
    )
    .await
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn an_mfa_user_in_a_deleted_organisation_gets_the_generic_failure(pool: PgPool) {
    let (t, u) = seed(&pool).await;
    turn_on(&pool, t, u).await;
    sqlx::query("UPDATE tenants SET deleted_at = now() WHERE id = $1")
        .bind(t)
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        go_with(&pool, None, None).await,
        Err(NativeError::InvalidCredentials)
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_temporary_password_mfa_user_sets_a_password_with_a_code_or_a_recovery_code(
    pool: PgPool,
) {
    let (t, u) = seed(&pool).await;
    let (secret, codes) = turn_on(&pool, t, u).await;
    // Back to the temporary password (its hash, must_change on).
    let hash = hash_password(PASSWORD).await.unwrap();
    let temp = |on: bool| {
        sqlx::query(
            "UPDATE user_credentials SET must_change = $2, password_hash = $3 WHERE user_id = $1",
        )
        .bind(u)
        .bind(on)
        .bind(hash.clone())
        .execute(&pool)
    };

    // Two steps: password alone asks for a new one and spends nothing; then the same code still works.
    temp(true).await.unwrap();
    let code = hotp(&secret, now_step() + 1);
    assert!(matches!(
        go_with(&pool, None, Some(&code)).await,
        Err(NativeError::PasswordChangeRequired)
    ));
    go_with(&pool, Some("another long password"), Some(&code))
        .await
        .unwrap();
    // A wrong code does not replace the temporary password.
    temp(true).await.unwrap();
    assert!(matches!(
        go_with(&pool, Some("yet another password"), Some("000000")).await,
        Err(NativeError::InvalidCredentials)
    ));
    let must: bool =
        sqlx::query_scalar("SELECT must_change FROM user_credentials WHERE user_id = $1")
            .bind(u)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(must);
    // A recovery code does the same.
    go_with(&pool, Some("yet another password"), Some(&codes[0]))
        .await
        .unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn turning_mfa_on_ends_the_other_sessions_and_keeps_the_current_one(pool: PgPool) {
    let (t, u) = seed(&pool).await;
    let current = sign_in(&pool, None).await.unwrap();
    let other = sign_in(&pool, None).await.unwrap();
    let e = mfa_enrol(&pool, &vault(), t, u, None).await.unwrap();
    let secret = b32_decode(&e.secret).unwrap();
    mfa_confirm(
        &pool,
        &vault(),
        t,
        u,
        &hotp(&secret, now_step()),
        Some(current.session_id),
        &ctx(),
    )
    .await
    .unwrap();
    let signer = Signer::from_pem(super::tokens::tests::TEST_KEY.as_bytes(), ISSUER).unwrap();
    assert!(matches!(
        refresh(&pool, &signer, &other.refresh_token, &ctx()).await,
        Err(NativeError::InvalidToken)
    ));
    refresh(&pool, &signer, &current.refresh_token, &ctx())
        .await
        .unwrap();
    let ended: i64 = sqlx::query_scalar(
        "SELECT (metadata->>'other_sessions_ended')::bigint FROM audit_logs WHERE action = 'auth.mfa_enabled'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(ended, 1);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn wrong_passwords_and_wrong_codes_share_one_failure_budget(pool: PgPool) {
    let (t, u) = seed(&pool).await;
    let e = mfa_enrol(&pool, &vault(), t, u, None).await.unwrap();
    let secret = b32_decode(&e.secret).unwrap();
    // Three wrong passwords, then two wrong codes at confirm: the sixth attempt of any kind is locked.
    let signer = Signer::from_pem(super::tokens::tests::TEST_KEY.as_bytes(), ISSUER).unwrap();
    for _ in 0..3 {
        let r = login(
            &pool,
            &signer,
            LoginRequest {
                email: EMAIL,
                password: "wrong password",
                new_password: None,
                remember: false,
                organisation: None,
            },
            &ctx(),
        )
        .await;
        assert!(matches!(r, Err(NativeError::InvalidCredentials)));
    }
    for _ in 0..2 {
        let r = mfa_confirm(&pool, &vault(), t, u, "000000", None, &ctx()).await;
        assert!(matches!(r, Err(NativeError::InvalidCredentials)));
    }
    let r = mfa_confirm(
        &pool,
        &vault(),
        t,
        u,
        &hotp(&secret, now_step()),
        None,
        &ctx(),
    )
    .await;
    assert!(matches!(r, Err(NativeError::Locked)));
    assert!(matches!(
        sign_in(&pool, None).await,
        Err(NativeError::Locked)
    ));
}
