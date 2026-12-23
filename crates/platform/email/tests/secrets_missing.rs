//! Without the server secret an e-mail password is refused, never stored as typed, and a sealed one fails with a plain message.
//! Its own file (its own process) because it removes `ATLAS_SECRETS_KEY` from the environment, which would race with the tests
//! that need it.
mod common;
use atlas_database::begin_tenant;
use atlas_email::{get_settings, put_settings, send_test, EmailTestInput};
use atlas_errors::ApiError;
use common::*;
use sqlx::PgPool;

#[sqlx::test(migrations = "../../../database/migrations")]
async fn without_the_server_secret_a_password_is_refused_and_a_sealed_one_fails_plainly(
    pool: PgPool,
) {
    std::env::remove_var("ATLAS_SECRETS_KEY");
    let w = world(&pool, "A").await;
    let save = |password: Option<&str>| {
        let (pool, tenant, user) = (pool.clone(), w.tenant, w.user);
        let mut i = input("127.0.0.1", 2525, true);
        i.username = Some("acme".into());
        i.password = password.map(Into::into);
        async move {
            let mut tx = begin_tenant(&pool, tenant).await.unwrap();
            let r = put_settings(&mut tx, &act(user), i).await;
            tx.commit().await.unwrap();
            r
        }
    };
    // Saving a password says why it cannot, and stores nothing (certainly not the typed text).
    let Err(ApiError::Validation(m)) = save(Some("s3cret-pw")).await else {
        panic!("a password must be refused")
    };
    assert!(
        m.contains("ATLAS_SECRETS_KEY") && !m.contains("s3cret"),
        "{m}"
    );
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM email_settings")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    // Settings without a password save fine, and the page can tell the key is missing.
    let s = save(None).await.unwrap();
    assert!(!s.password_set && !s.secrets_key_configured);

    // A password sealed earlier (by a server that had the key) cannot be opened now: a plain failure that is retried (a worker without the key loses nothing). No panic, no
    // plaintext fallback, and the mail server is never contacted (nothing listens on the port).
    let sealed = atlas_ai::Vault::from_hex(KEY)
        .unwrap()
        .seal(w.tenant, "s3cret-pw")
        .unwrap();
    sqlx::query("UPDATE email_settings SET password = $1, password_sealed = true")
        .bind(&sealed)
        .execute(&pool)
        .await
        .unwrap();
    queue_one(&pool, &w).await.unwrap();
    work(&pool).await;
    let m = status(&pool, &w).await;
    assert_eq!(m.status, "queued");
    let e = m.last_error.unwrap();
    assert!(
        e.contains("ATLAS_SECRETS_KEY") && !e.contains("s3cret") && !e.contains("v1:"),
        "{e}"
    );
    assert_eq!(m.attempts, 1, "tried once and waiting for the next try");
    // After the last try it is failed, and the key coming back lets Send again recover it (see email_breaker_key.rs).
    for _ in 1..atlas_email::MAX_ATTEMPTS {
        work(&pool).await;
    }
    assert_eq!(status(&pool, &w).await.status, "failed");
    // The test e-mail says the same, as a validation message.
    let r = send_test(
        &pool,
        w.tenant,
        &act(w.user),
        EmailTestInput {
            to: "me@example.test".into(),
        },
    )
    .await;
    assert!(
        matches!(&r, Err(ApiError::Validation(m)) if m.contains("ATLAS_SECRETS_KEY")),
        "{r:?}"
    );
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(get_settings(&mut tx).await.unwrap().password_set);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn an_old_plaintext_password_keeps_working_without_the_secret_and_stays_as_it_is(
    pool: PgPool,
) {
    std::env::remove_var("ATLAS_SECRETS_KEY");
    let w = world(&pool, "A").await;
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = i32::from(l.local_addr().unwrap().port());
    let fake = fake_smtp(l, false).await;
    configure(&pool, &w, port).await;
    sqlx::query(
        "UPDATE email_settings SET username = 'acme', password = 'old-pw', password_sealed = false",
    )
    .execute(&pool)
    .await
    .unwrap();
    queue_one(&pool, &w).await.unwrap();
    work(&pool).await;
    assert_eq!(status(&pool, &w).await.status, "sent");
    assert_eq!(
        *fake.auths.lock().unwrap(),
        vec![format!("AUTH PLAIN {}", plain_login("acme", "old-pw"))]
    );
    let sealed: bool = sqlx::query_scalar("SELECT password_sealed FROM email_settings")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!sealed, "nothing to seal with");
}
