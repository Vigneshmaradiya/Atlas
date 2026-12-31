use super::tokens::tests::TEST_KEY;
use super::*;
use sqlx::PgPool;

const ISSUER: &str = "http://atlas.test";
const PASSWORD: &str = "correct horse battery";

fn signer() -> Signer {
    Signer::from_pem(TEST_KEY.as_bytes(), ISSUER).unwrap()
}

fn ctx<'a>() -> ClientCtx<'a> {
    ClientCtx {
        ip: "10.0.0.1",
        limit_by_ip: true,
        user_agent: Some("tests"),
        request_id: Some("rid-1"),
    }
}

/// A tenant with one native user who can sign in with `PASSWORD`.
async fn seed(pool: &PgPool, tenant: &str, email: &str) -> (Uuid, Uuid) {
    let t: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(tenant)
        .fetch_one(pool)
        .await
        .unwrap();
    let u: Uuid = sqlx::query_scalar("INSERT INTO users (tenant_id, issuer, subject, email, display_name) VALUES ($1, $2, $3, $4, 'Test Person') RETURNING id")
        .bind(t)
        .bind(ISSUER)
        .bind(Uuid::new_v4().to_string())
        .bind(email)
        .fetch_one(pool)
        .await
        .unwrap();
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

async fn sign_in(pool: &PgPool, email: &str, password: &str) -> Result<Issued> {
    login(
        pool,
        &signer(),
        LoginRequest {
            email,
            password,
            new_password: None,
            remember: false,
            organisation: None,
        },
        &ctx(),
    )
    .await
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn right_password_signs_in_and_every_failure_looks_the_same(pool: PgPool) {
    let (_, user) = seed(&pool, "A", "ann@acme.test").await;
    let ok = sign_in(&pool, "  ANN@acme.test ", PASSWORD).await.unwrap();
    assert_eq!(ok.user_id, user);
    // The token is accepted by the verifier every handler already uses, and names the stored subject.
    let claims = signer().verifier().verify(&ok.access_token).await.unwrap();
    assert_eq!(claims.sub, ok.subject);
    // Wrong password, unknown email: the same error.
    assert!(matches!(
        sign_in(&pool, "ann@acme.test", "wrong password!").await,
        Err(NativeError::InvalidCredentials)
    ));
    assert!(matches!(
        sign_in(&pool, "nobody@acme.test", PASSWORD).await,
        Err(NativeError::InvalidCredentials)
    ));
    // A deactivated person with the right password gets the same answer.
    sqlx::query("UPDATE users SET active = false WHERE id = $1")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        sign_in(&pool, "ann@acme.test", PASSWORD).await,
        Err(NativeError::InvalidCredentials)
    ));
    // A user of another issuer (an account from before Atlas signed people in itself) has no credential here.
    assert!(matches!(
        login(
            &pool,
            &Signer::from_pem(TEST_KEY.as_bytes(), "http://elsewhere.test").unwrap(),
            LoginRequest {
                email: "ann@acme.test",
                password: PASSWORD,
                new_password: None,
                remember: false,
                organisation: None,
            },
            &ctx()
        )
        .await,
        Err(NativeError::InvalidCredentials)
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn five_failures_lock_the_account_even_for_the_right_password_and_for_unknown_emails(
    pool: PgPool,
) {
    seed(&pool, "A", "ann@acme.test").await;
    for _ in 0..5 {
        assert!(matches!(
            sign_in(&pool, "ann@acme.test", "wrong password!").await,
            Err(NativeError::InvalidCredentials)
        ));
        assert!(matches!(
            sign_in(&pool, "ghost@acme.test", "wrong password!").await,
            Err(NativeError::InvalidCredentials)
        ));
    }
    assert!(matches!(
        sign_in(&pool, "ann@acme.test", PASSWORD).await,
        Err(NativeError::Locked)
    ));
    assert!(
        matches!(
            sign_in(&pool, "ghost@acme.test", PASSWORD).await,
            Err(NativeError::Locked)
        ),
        "unknown emails lock too, so lockout reveals nothing"
    );
    // Another account from a quiet IP is unaffected.
    seed(&pool, "B", "bea@globex.test").await;
    let other_ip = ClientCtx {
        ip: "10.0.0.2",
        ..ctx()
    };
    login(
        &pool,
        &signer(),
        LoginRequest {
            email: "bea@globex.test",
            password: PASSWORD,
            new_password: None,
            remember: false,
            organisation: None,
        },
        &other_ip,
    )
    .await
    .unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn thirty_failures_from_one_ip_block_that_ip(pool: PgPool) {
    seed(&pool, "A", "ann@acme.test").await;
    for i in 0..30 {
        sqlx::query("INSERT INTO login_attempts (kind, subject, ip, succeeded) VALUES ('login', $1, '10.9.9.9', false)").bind(format!("x{i}@y.test")).execute(&pool).await.unwrap();
    }
    let blocked = ClientCtx {
        ip: "10.9.9.9",
        ..ctx()
    };
    let r = login(
        &pool,
        &signer(),
        LoginRequest {
            email: "ann@acme.test",
            password: PASSWORD,
            new_password: None,
            remember: false,
            organisation: None,
        },
        &blocked,
    )
    .await;
    assert!(matches!(r, Err(NativeError::Locked)));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn the_address_limit_is_skipped_when_the_address_is_only_a_proxy(pool: PgPool) {
    seed(&pool, "A", "ann@acme.test").await;
    for i in 0..40 {
        sqlx::query("INSERT INTO login_attempts (kind, subject, ip, succeeded) VALUES ('login', $1, '127.0.0.1', false)").bind(format!("x{i}@y.test")).execute(&pool).await.unwrap();
    }
    let behind_proxy = ClientCtx {
        ip: "127.0.0.1",
        limit_by_ip: false,
        ..ctx()
    };
    let r = login(
        &pool,
        &signer(),
        LoginRequest {
            email: "ann@acme.test",
            password: PASSWORD,
            new_password: None,
            remember: false,
            organisation: None,
        },
        &behind_proxy,
    )
    .await;
    assert!(
        r.is_ok(),
        "other people's failures must not lock this person out"
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn refresh_rotates_and_a_replayed_token_revokes_the_whole_session(pool: PgPool) {
    seed(&pool, "A", "ann@acme.test").await;
    let first = sign_in(&pool, "ann@acme.test", PASSWORD).await.unwrap();
    let second = refresh(&pool, &signer(), &first.refresh_token, &ctx())
        .await
        .unwrap();
    assert_ne!(first.refresh_token, second.refresh_token);
    assert_eq!(first.session_id, second.session_id);
    // Only hashes are stored.
    let stored: i64 =
        sqlx::query_scalar("SELECT count(*) FROM refresh_tokens WHERE token_hash IN ($1, $2)")
            .bind(&first.refresh_token)
            .bind(&second.refresh_token)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored, 0);
    // The old token comes back: theft. It is refused and the family dies, including the newest token.
    assert!(matches!(
        refresh(&pool, &signer(), &first.refresh_token, &ctx()).await,
        Err(NativeError::InvalidToken)
    ));
    assert!(matches!(
        refresh(&pool, &signer(), &second.refresh_token, &ctx()).await,
        Err(NativeError::InvalidToken)
    ));
    let reason: String =
        sqlx::query_scalar("SELECT revoked_reason FROM auth_sessions WHERE id = $1")
            .bind(first.session_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(reason, "reuse_detected");
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'auth.session_reuse_detected'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);
    // A different session of the same person is not touched.
    let other = sign_in(&pool, "ann@acme.test", PASSWORD).await.unwrap();
    refresh(&pool, &signer(), &other.refresh_token, &ctx())
        .await
        .unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn refresh_refuses_expired_tokens_and_deactivated_users_and_logout_ends_the_session(
    pool: PgPool,
) {
    let (_, user) = seed(&pool, "A", "ann@acme.test").await;
    let a = sign_in(&pool, "ann@acme.test", PASSWORD).await.unwrap();
    sqlx::query("UPDATE refresh_tokens SET expires_at = now() - interval '1 minute'")
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        refresh(&pool, &signer(), &a.refresh_token, &ctx()).await,
        Err(NativeError::InvalidToken)
    ));

    let b = sign_in(&pool, "ann@acme.test", PASSWORD).await.unwrap();
    sqlx::query("UPDATE users SET active = false WHERE id = $1")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        refresh(&pool, &signer(), &b.refresh_token, &ctx()).await,
        Err(NativeError::InvalidToken)
    ));
    sqlx::query("UPDATE users SET active = true WHERE id = $1")
        .bind(user)
        .execute(&pool)
        .await
        .unwrap();

    let c = sign_in(&pool, "ann@acme.test", PASSWORD).await.unwrap();
    logout(&pool, &c.refresh_token, &ctx()).await.unwrap();
    logout(&pool, &c.refresh_token, &ctx()).await.unwrap(); // twice is fine
    assert!(matches!(
        refresh(&pool, &signer(), &c.refresh_token, &ctx()).await,
        Err(NativeError::InvalidToken)
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn reset_token_works_once_expires_and_ends_sessions(pool: PgPool) {
    let (t, u) = seed(&pool, "A", "ann@acme.test").await;
    let live = sign_in(&pool, "ann@acme.test", PASSWORD).await.unwrap();

    let mut tx = begin_tenant(&pool, t).await.unwrap();
    let (token, _) = issue_reset(&mut tx, u, None).await.unwrap();
    tx.commit().await.unwrap();
    let stored: i64 =
        sqlx::query_scalar("SELECT count(*) FROM password_resets WHERE token_hash = $1")
            .bind(&token)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored, 0, "only the hash is stored");

    // A password the policy refuses leaves the link usable.
    assert!(matches!(
        reset_with_token(&pool, ISSUER, &token, "short", &ctx()).await,
        Err(NativeError::Policy(_))
    ));
    reset_with_token(&pool, ISSUER, &token, "brand new passphrase", &ctx())
        .await
        .unwrap();
    // Single use.
    assert!(matches!(
        reset_with_token(&pool, ISSUER, &token, "another passphrase!", &ctx()).await,
        Err(NativeError::InvalidToken)
    ));
    // The new password works, the old one and the old session do not.
    sign_in(&pool, "ann@acme.test", "brand new passphrase")
        .await
        .unwrap();
    assert!(matches!(
        sign_in(&pool, "ann@acme.test", PASSWORD).await,
        Err(NativeError::InvalidCredentials)
    ));
    assert!(matches!(
        refresh(&pool, &signer(), &live.refresh_token, &ctx()).await,
        Err(NativeError::InvalidToken)
    ));

    // Expiry (30 minutes).
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    let (late, _) = issue_reset(&mut tx, u, None).await.unwrap();
    tx.commit().await.unwrap();
    sqlx::query(
        "UPDATE password_resets SET expires_at = now() - interval '1 second' WHERE used_at IS NULL",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert!(matches!(
        reset_with_token(&pool, ISSUER, &late, "yet another passphrase", &ctx()).await,
        Err(NativeError::InvalidToken)
    ));
    assert!(matches!(
        reset_with_token(&pool, ISSUER, "nonsense", "yet another passphrase", &ctx()).await,
        Err(NativeError::InvalidToken)
    ));

    // A newer link replaces the earlier one.
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    let (first, _) = issue_reset(&mut tx, u, None).await.unwrap();
    let (second, _) = issue_reset(&mut tx, u, None).await.unwrap();
    tx.commit().await.unwrap();
    assert!(matches!(
        reset_with_token(&pool, ISSUER, &first, "yet another passphrase", &ctx()).await,
        Err(NativeError::InvalidToken)
    ));
    reset_with_token(&pool, ISSUER, &second, "yet another passphrase", &ctx())
        .await
        .unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_temporary_password_cannot_sign_in_until_a_new_one_is_chosen(pool: PgPool) {
    let (t, u) = seed(&pool, "A", "ann@acme.test").await;
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    store_credential(
        &mut tx,
        u,
        &hash_password("temp-pass-0123456").await.unwrap(),
        true,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(matches!(
        sign_in(&pool, "ann@acme.test", "temp-pass-0123456").await,
        Err(NativeError::PasswordChangeRequired)
    ));
    let with = |new: &'static str| LoginRequest {
        email: "ann@acme.test",
        password: "temp-pass-0123456",
        new_password: Some(new),
        remember: true,
        organisation: None,
    };
    assert!(matches!(
        login(&pool, &signer(), with("short"), &ctx()).await,
        Err(NativeError::Policy(_))
    ));
    assert!(matches!(
        login(&pool, &signer(), with("temp-pass-0123456"), &ctx()).await,
        Err(NativeError::Policy(_))
    ));
    let ok = login(&pool, &signer(), with("my own passphrase"), &ctx())
        .await
        .unwrap();
    assert_eq!(ok.cookie_max_age, Some(7 * 86_400)); // remember me: a persistent cookie
    sign_in(&pool, "ann@acme.test", "my own passphrase")
        .await
        .unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn changing_the_password_needs_the_current_one_and_ends_the_other_sessions(pool: PgPool) {
    let (t, u) = seed(&pool, "A", "ann@acme.test").await;
    let phone = sign_in(&pool, "ann@acme.test", PASSWORD).await.unwrap();
    let laptop = sign_in(&pool, "ann@acme.test", PASSWORD).await.unwrap();
    assert!(matches!(
        change_password(
            &pool,
            t,
            u,
            "not my password",
            "a fresh passphrase",
            None,
            &ctx()
        )
        .await,
        Err(NativeError::InvalidCredentials)
    ));
    assert!(matches!(
        change_password(&pool, t, u, PASSWORD, "short", None, &ctx()).await,
        Err(NativeError::Policy(_))
    ));
    change_password(
        &pool,
        t,
        u,
        PASSWORD,
        "a fresh passphrase",
        Some(laptop.session_id),
        &ctx(),
    )
    .await
    .unwrap();
    assert!(matches!(
        refresh(&pool, &signer(), &phone.refresh_token, &ctx()).await,
        Err(NativeError::InvalidToken)
    ));
    refresh(&pool, &signer(), &laptop.refresh_token, &ctx())
        .await
        .unwrap();
    // Sign out everywhere ends the rest.
    assert_eq!(logout_all(&pool, t, u, &ctx()).await.unwrap(), 1);
    assert!(sessions(&pool, t, u).await.unwrap().is_empty());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn forgot_password_queues_a_link_only_for_a_real_active_account(pool: PgPool) {
    let (_, u) = seed(&pool, "A", "ann@acme.test").await;
    forgot_now(
        &pool,
        &OutboxMailer,
        ISSUER,
        "http://atlas.test",
        "nobody@acme.test",
        None,
    )
    .await
    .unwrap();
    let none: i64 = sqlx::query_scalar("SELECT count(*) FROM mail_outbox")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(none, 0);
    // The public entry point answers the same for an unknown email, and is rate limited per email.
    let mailer: Arc<dyn Mailer> = Arc::new(OutboxMailer);
    for _ in 0..5 {
        forgot(
            &pool,
            mailer.clone(),
            ISSUER,
            "http://atlas.test",
            "nobody@acme.test",
            &ctx(),
        )
        .await
        .unwrap();
    }
    assert!(matches!(
        forgot(
            &pool,
            mailer,
            ISSUER,
            "http://atlas.test",
            "nobody@acme.test",
            &ctx()
        )
        .await,
        Err(NativeError::Locked)
    ));

    forgot_now(
        &pool,
        &OutboxMailer,
        ISSUER,
        "http://atlas.test",
        "ann@acme.test",
        None,
    )
    .await
    .unwrap();
    let body: String =
        sqlx::query_scalar("SELECT body FROM mail_outbox WHERE to_email = 'ann@acme.test'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let token = body
        .split("token=")
        .nth(1)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .to_owned();
    reset_with_token(&pool, ISSUER, &token, "emailed link passphrase", &ctx())
        .await
        .unwrap();

    sqlx::query("UPDATE users SET active = false WHERE id = $1")
        .bind(u)
        .execute(&pool)
        .await
        .unwrap();
    forgot_now(
        &pool,
        &OutboxMailer,
        ISSUER,
        "http://atlas.test",
        "ann@acme.test",
        None,
    )
    .await
    .unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM mail_outbox")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1, "no new mail for a deactivated person");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn row_level_security_hides_other_tenants_and_the_attempts_table_entirely(pool: PgPool) {
    let (ta, ua) = seed(&pool, "A", "ann@acme.test").await;
    let (tb, _) = seed(&pool, "B", "bea@globex.test").await;
    sign_in(&pool, "ann@acme.test", PASSWORD).await.unwrap();
    forgot_now(
        &pool,
        &OutboxMailer,
        ISSUER,
        "http://atlas.test",
        "ann@acme.test",
        None,
    )
    .await
    .unwrap();
    let mut tx = begin_tenant(&pool, ta).await.unwrap();
    issue_reset(&mut tx, ua, None).await.unwrap();
    tx.commit().await.unwrap();

    let mut b = begin_tenant(&pool, tb).await.unwrap();
    for table in [
        "user_credentials",
        "auth_sessions",
        "refresh_tokens",
        "password_resets",
        "mail_outbox",
    ] {
        let seen: i64 =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
                .fetch_one(&mut *b)
                .await
                .unwrap();
        // B only ever sees its own credential.
        assert_eq!(
            seen,
            if table == "user_credentials" { 1 } else { 0 },
            "{table}"
        );
    }
    // A cannot be written to from B's transaction.
    let forged = sqlx::query("INSERT INTO auth_sessions (tenant_id, user_id, remember, expires_at) VALUES ($1, $2, false, now())").bind(ta).bind(ua).execute(&mut *b).await;
    assert!(forged.is_err());
    b.rollback().await.unwrap();
    // The attempts table has no grant for the app role at all.
    let mut tx = begin_tenant(&pool, ta).await.unwrap();
    assert!(sqlx::query("SELECT count(*) FROM login_attempts")
        .fetch_one(&mut *tx)
        .await
        .is_err());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn nothing_returned_to_callers_carries_a_hash_or_token(pool: PgPool) {
    let (t, u) = seed(&pool, "A", "ann@acme.test").await;
    let issued = sign_in(&pool, "ann@acme.test", PASSWORD).await.unwrap();
    let listing = format!("{:?}", sessions(&pool, t, u).await.unwrap());
    assert!(!listing.contains("argon2") && !listing.contains(&issued.refresh_token));
    assert!(!listing.contains("password_hash"));
}

/// A user left over from another identity provider (different issuer and subject, no credential) becomes a native
/// account the first time a reset link is redeemed, and can then sign in; their roles and row are unchanged.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_user_of_another_issuer_is_adopted_when_their_first_password_is_set(pool: PgPool) {
    let (t, u) = seed(&pool, "A", "ann@acme.test").await;
    sqlx::query("UPDATE users SET issuer = 'http://old-idp.test/realms/atlas', subject = 'old-sub' WHERE id = $1")
        .bind(u)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM user_credentials WHERE user_id = $1")
        .bind(u)
        .execute(&pool)
        .await
        .unwrap();
    assert!(sign_in(&pool, "ann@acme.test", PASSWORD).await.is_err());

    let mut tx = begin_tenant(&pool, t).await.unwrap();
    let (token, _) = issue_reset(&mut tx, u, None).await.unwrap();
    tx.commit().await.unwrap();
    reset_with_token(&pool, ISSUER, &token, "adopted passphrase", &ctx())
        .await
        .unwrap();

    let (issuer, subject): (String, String) =
        sqlx::query_as("SELECT issuer, subject FROM users WHERE id = $1")
            .bind(u)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(issuer, ISSUER);
    assert_ne!(subject, "old-sub");
    sign_in(&pool, "ann@acme.test", "adopted passphrase")
        .await
        .unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_deleted_organisation_cannot_sign_in_refresh_or_reset_but_others_can(pool: PgPool) {
    let (acme, _) = seed(&pool, "Acme", "ann@acme.test").await;
    seed(&pool, "Beta", "bob@beta.test").await;
    let first = sign_in(&pool, "ann@acme.test", PASSWORD).await.unwrap();
    let subject = first.subject.clone();
    assert!(crate::users::find_user(&pool, ISSUER, &subject)
        .await
        .unwrap()
        .is_some());
    let mut tx = begin_tenant(&pool, acme).await.unwrap();
    sqlx::query("SELECT organisation_delete()")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // Sign-in answers like a wrong password; the old refresh token and access token stop working; reset finds nobody.
    assert!(matches!(
        sign_in(&pool, "ann@acme.test", PASSWORD).await,
        Err(NativeError::InvalidCredentials)
    ));
    assert!(refresh(&pool, &signer(), &first.refresh_token, &ctx())
        .await
        .is_err());
    assert!(crate::users::find_user(&pool, ISSUER, &subject)
        .await
        .unwrap()
        .is_none());
    let sessions: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM auth_sessions WHERE tenant_id = $1 AND revoked_at IS NULL",
    )
    .bind(acme)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(sessions, 0);
    // The other organisation is untouched.
    sign_in(&pool, "bob@beta.test", PASSWORD).await.unwrap();
    // Deleting twice is refused (the organisation is already gone).
    let mut tx = begin_tenant(&pool, acme).await.unwrap();
    assert!(sqlx::query("SELECT organisation_delete()")
        .execute(&mut *tx)
        .await
        .is_err());
}
