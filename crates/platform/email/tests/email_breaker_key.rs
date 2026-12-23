//! Breaker attacks that change ATLAS_SECRETS_KEY while the process runs: own test binary, one test at a time, so no other
//! test sees the key move.
use atlas_database::begin_tenant;
use atlas_email::put_settings;
use sqlx::PgPool;
use tokio::net::TcpListener;

mod common;
use common::*;

/// These tests move ATLAS_SECRETS_KEY, so they run one at a time.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

const KEY_B: &str = "ffeeddccbbaa99887766554433221100ffeeddccbbaa99887766554433221100";

/// A wrong or rotated key: the mail fails with a plain message (no panic, no secret), and once the right key is back "Send
/// again" delivers it with the real password.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_rotated_key_fails_plainly_and_send_again_recovers_with_the_old_key(pool: PgPool) {
    let _one = ONE_AT_A_TIME.lock().await;
    set_key();
    let w = world(&pool, "A").await;
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = i32::from(l.local_addr().unwrap().port());
    let fake = fake_smtp(l, false).await;
    let mut i = input("127.0.0.1", port, true);
    i.username = Some("acme".into());
    i.password = Some("s3cret-pw".into());
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    put_settings(&mut tx, &act(w.user), i).await.unwrap();
    tx.commit().await.unwrap();

    std::env::set_var("ATLAS_SECRETS_KEY", KEY_B);
    let first = queue_one(&pool, &w).await.unwrap();
    for _ in 0..atlas_email::MAX_ATTEMPTS {
        work(&pool).await;
    }
    let m = status(&pool, &w).await;
    assert_eq!(m.status, "failed");
    let err = m.last_error.clone().unwrap();
    assert!(!err.contains("s3cret") && !err.contains("v1:"), "{err}");
    assert!(
        fake.mails.lock().unwrap().is_empty(),
        "nothing may go out without the password"
    );

    set_key();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    atlas_email::resend(&mut tx, &act(w.user), first.id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    work(&pool).await;
    assert_eq!(fake.mails.lock().unwrap().len(), 1);
    assert_eq!(
        *fake.auths.lock().unwrap(),
        vec![format!("AUTH PLAIN {}", plain_login("acme", "s3cret-pw"))]
    );
}

/// "Existing plaintext rows are encrypted on first read (never lost)": a legacy password the old rules allowed (256 characters)
/// must still send after the key is set. Sealing a 256-character accented one trips the new 1024-character column check, so
/// the worker errors on every try and the mail never goes out.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn control_a_long_ascii_legacy_password_is_sealed_and_sent(pool: PgPool) {
    legacy(pool, "e".repeat(256)).await;
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_long_accented_legacy_password_is_not_lost_when_the_key_arrives(pool: PgPool) {
    legacy(pool, "é".repeat(256)).await;
}

async fn legacy(pool: PgPool, pw: String) {
    let _one = ONE_AT_A_TIME.lock().await;
    set_key();
    let w = world(&pool, "A").await;
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = i32::from(l.local_addr().unwrap().port());
    let fake = fake_smtp(l, false).await;
    sqlx::query(
        "INSERT INTO email_settings (tenant_id, enabled, host, port, security, username, password, from_address, user_hourly_limit)
         VALUES ($1, true, '127.0.0.1', $2, 'none', 'acme', $3, 'orders@acme.test', 20)",
    )
    .bind(w.tenant)
    .bind(port)
    .bind(&pw)
    .execute(&pool)
    .await
    .unwrap();
    queue_one(&pool, &w).await.unwrap();
    for _ in 0..atlas_email::MAX_ATTEMPTS {
        work(&pool).await;
    }
    let m = status(&pool, &w).await;
    assert_eq!(
        m.status, "sent",
        "attempts {} err {:?}",
        m.attempts, m.last_error
    );
    assert_eq!(
        *fake.auths.lock().unwrap(),
        vec![format!("AUTH PLAIN {}", plain_login("acme", &pw))]
    );
}

/// A worker started without (or with another) key loses nothing: the mail waits for its next try, and goes out once the key is back.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_worker_without_the_key_retries_and_delivers_once_the_key_is_back(pool: PgPool) {
    let _one = ONE_AT_A_TIME.lock().await;
    set_key();
    let w = world(&pool, "A").await;
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = i32::from(l.local_addr().unwrap().port());
    let fake = fake_smtp(l, false).await;
    let mut i = input("127.0.0.1", port, true);
    i.username = Some("acme".into());
    i.password = Some("s3cret-pw".into());
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    put_settings(&mut tx, &act(w.user), i).await.unwrap();
    tx.commit().await.unwrap();
    queue_one(&pool, &w).await.unwrap();
    std::env::remove_var("ATLAS_SECRETS_KEY");
    work(&pool).await;
    let m = status(&pool, &w).await;
    assert_eq!((m.status.as_str(), m.attempts), ("queued", 1));
    assert!(fake.mails.lock().unwrap().is_empty());
    set_key();
    work(&pool).await;
    assert_eq!(status(&pool, &w).await.status, "sent");
    assert_eq!(fake.mails.lock().unwrap().len(), 1);
}
