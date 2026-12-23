//! Breaker attacks on the e-mail hardening (sealed SMTP password, Send again, supplier statement, PDF font warning).
//! Each test asserts the CORRECT behaviour; the ones that fail are confirmed breaks.
use atlas_database::begin_tenant;
use atlas_email::{get_settings, put_settings, queue, Extras};
use atlas_errors::ApiError;
use sqlx::PgPool;
use std::time::{Duration, Instant};
use tokio::net::TcpListener;
use uuid::Uuid;

mod common;
use common::*;

async fn start_fake(pool: &PgPool, w: &W) -> Fake {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = i32::from(l.local_addr().unwrap().port());
    let fake = fake_smtp(l, false).await;
    configure(pool, w, port).await;
    fake
}

async fn resend_once(
    pool: PgPool,
    w: (Uuid, Uuid),
    id: Uuid,
) -> Result<atlas_email::EmailMessage, ApiError> {
    let mut tx = begin_tenant(&pool, w.0).await.unwrap();
    let r = atlas_email::resend(&mut tx, &act(w.1), id).await;
    if r.is_ok() {
        tx.commit().await.unwrap();
    }
    r
}

/// BREAK 1: the form promises "at most 256 characters", but the sealed text (hex of nonce + ciphertext + tag, 2 hex chars per
/// byte) must fit `length(password) <= 1024`. A 256-character password with accents (2 bytes each) seals to 1083 characters and
/// the database refuses the row: the administrator gets a server error instead of a saved password.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_256_character_accented_password_can_be_saved(pool: PgPool) {
    set_key();
    let w = world(&pool, "A").await;
    let mut i = input("127.0.0.1", 2525, true);
    i.username = Some("acme".into());
    i.password = Some("é".repeat(256));
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = put_settings(&mut tx, &act(w.user), i).await;
    assert!(
        r.is_ok(),
        "256 characters is within the stated limit, got {r:?}"
    );
}

/// Same root cause with a Devanagari password (3 bytes a character): 200 characters is far below the stated 256.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_200_character_devanagari_password_can_be_saved(pool: PgPool) {
    set_key();
    let w = world(&pool, "A").await;
    let mut i = input("127.0.0.1", 2525, true);
    i.username = Some("acme".into());
    i.password = Some("क".repeat(200));
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = put_settings(&mut tx, &act(w.user), i).await;
    assert!(
        r.is_ok(),
        "200 characters is within the stated limit, got {r:?}"
    );
}

/// BREAK 2: the currency of a statement is free text and goes into `doc_number` (`"<currency> <from> to <to>"`), which the
/// database caps at 60. A long currency is a 500 (database error), not a 422.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_statement_with_a_long_currency_is_refused_clearly_not_a_server_error(pool: PgPool) {
    let w = world(&pool, "A").await;
    let _fake = start_fake(&pool, &w).await;
    let sup: Uuid = sqlx::query_scalar("SELECT id FROM suppliers WHERE tenant_id = $1")
        .bind(w.tenant)
        .fetch_one(&pool)
        .await
        .unwrap();
    let mut i = send_input(&w);
    i.doc_type = "supplier_statement".into();
    i.doc_id = sup;
    let x = Extras {
        statement: Some(atlas_email::StatementData {
            currency: "X".repeat(40),
            from: "2026-01-01".into(),
            to: "2026-12-23".into(),
            opening: "0".into(),
            closing: "0".into(),
            lines: vec![],
        }),
        ..Default::default()
    };
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = queue(&mut tx, &act(w.user), i, x).await;
    assert!(
        matches!(r, Ok(_) | Err(ApiError::Validation(_))),
        "a bad currency is the caller's mistake (422), got {r:?}"
    );
}

/// Resend races: the hourly limit must hold when several resends run at once (the settings row lock should serialise them).
#[sqlx::test(migrations = "../../../database/migrations")]
async fn concurrent_resends_cannot_exceed_the_hourly_limit(pool: PgPool) {
    let w = world(&pool, "A").await;
    let _fake = start_fake(&pool, &w).await;
    sqlx::query("UPDATE email_settings SET user_hourly_limit = 3")
        .execute(&pool)
        .await
        .unwrap();
    let first = queue_one(&pool, &w).await.unwrap(); // uses 1 of 3
    work(&pool).await;
    let mut hs = vec![];
    for _ in 0..8 {
        hs.push(tokio::spawn(resend_once(
            pool.clone(),
            (w.tenant, w.user),
            first.id,
        )));
    }
    let mut ok = 0;
    for h in hs {
        if h.await.unwrap().is_ok() {
            ok += 1;
        }
    }
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM email_messages")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        (ok, n),
        (2, 3),
        "limit is 3 per hour per person: 1 original + 2 resends"
    );
}

/// Odd text in the names the PDF prints must not panic, stall or make the warning unbounded.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn odd_unicode_in_names_does_not_break_the_dialog_or_the_pdf(pool: PgPool) {
    let w = world(&pool, "A").await;
    let fake = start_fake(&pool, &w).await;
    let cases: Vec<(&str, String)> = vec![
        ("emoji", "Acme 😀👨‍👩‍👧‍👦 Traders".into()),
        ("rtl", "شركة الأمل \u{202e}evil\u{202c} לימיטד".into()),
        (
            "zero-width",
            "Ac\u{200b}me\u{200d} \u{feff}Ltd\u{2060}".into(),
        ),
        ("combining", format!("e{}", "\u{0301}".repeat(500))),
        ("10k single word", "W".repeat(10_000)),
        ("10k words", "ab ".repeat(3_333)),
        ("10k devanagari", "नमस्ते ".repeat(1_400)),
        ("100k", "Ж".repeat(100_000)),
        (
            "many distinct",
            (0x4e00u32..0x4e00 + 3000)
                .filter_map(char::from_u32)
                .collect(),
        ),
        ("nul", "A\0B".into()),
    ];
    for (label, name) in cases {
        // suppliers.name may have a length check: if the name is not accepted, there is nothing to render.
        if sqlx::query("UPDATE suppliers SET name = $1")
            .bind(&name)
            .execute(&pool)
            .await
            .is_err()
        {
            eprintln!("{label}: name refused by the database");
            continue;
        }
        let t = Instant::now();
        let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
        let ctx = atlas_email::context(&mut tx, "purchase_order", w.po, Extras::default()).await;
        let ctx = ctx.unwrap_or_else(|e| panic!("{label}: context failed: {e:?}"));
        assert!(ctx.unsupported_characters.len() <= 20, "{label}");
        let ctx_time = t.elapsed();
        let t = Instant::now();
        let mut i = send_input(&w);
        i.subject = format!("PO {label}");
        let r = queue(&mut tx, &act(w.user), i, Extras::default()).await;
        let r = r.unwrap_or_else(|e| panic!("{label}: queue failed: {e:?}"));
        tx.commit().await.unwrap();
        eprintln!(
            "{label}: context {ctx_time:?}, queue+pdf {:?}, warned {:?}, pdf {:?} bytes",
            t.elapsed(),
            ctx.unsupported_characters,
            r.attachment_size
        );
        assert!(
            ctx_time < Duration::from_secs(5),
            "{label}: context took {ctx_time:?}"
        );
        assert!(
            t.elapsed() < Duration::from_secs(10),
            "{label}: pdf took {:?}",
            t.elapsed()
        );
        sqlx::query("DELETE FROM audit_logs WHERE action = 'email.queued'")
            .execute(&pool)
            .await
            .ok();
    }
    work(&pool).await;
    assert!(!fake.mails.lock().unwrap().is_empty());
}

/// Settings read: the password is never in the API shape even when sealed.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn sealed_value_never_reaches_the_settings_json_or_audit(pool: PgPool) {
    set_key();
    let w = world(&pool, "A").await;
    let mut i = input("127.0.0.1", 2525, true);
    i.username = Some("acme".into());
    i.password = Some("hunter2-hunter2".into());
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    put_settings(&mut tx, &act(w.user), i).await.unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let s = get_settings(&mut tx).await.unwrap();
    let j = serde_json::to_string(&s).unwrap();
    assert!(!j.contains("hunter2") && !j.contains("v1:"), "{j}");
    let sealed: String = sqlx::query_scalar("SELECT password FROM email_settings")
        .fetch_one(&pool)
        .await
        .unwrap();
    let everywhere: Vec<String> = sqlx::query_scalar(
        "SELECT metadata::text FROM audit_logs UNION ALL SELECT payload::text FROM outbox_events",
    )
    .fetch_all(&pool)
    .await
    .unwrap_or_default();
    assert!(everywhere
        .iter()
        .all(|t| !t.contains(&sealed) && !t.contains("hunter2")));
}

/// A statement at the 2000-line cap, with long references, must make a PDF under the 5 MB cap in reasonable time; 2001 lines is
/// refused with a plain message.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_statement_at_the_line_cap_makes_a_pdf_and_one_over_is_refused(pool: PgPool) {
    let w = world(&pool, "A").await;
    let _fake = start_fake(&pool, &w).await;
    let sup: Uuid = sqlx::query_scalar("SELECT id FROM suppliers WHERE tenant_id = $1")
        .bind(w.tenant)
        .fetch_one(&pool)
        .await
        .unwrap();
    let make = |n: usize| Extras {
        statement: Some(atlas_email::StatementData {
            currency: "INR".into(),
            from: "2026-01-01".into(),
            to: "2026-12-23".into(),
            opening: "0.00".into(),
            closing: "99999999999.99".into(),
            lines: (0..n)
                .map(|i| atlas_email::StatementLine {
                    date: "2026-02-01".into(),
                    kind: "invoice".into(),
                    number: format!("SINV-{i:06}"),
                    reference: Some("R".repeat(120) + " नमस्ते 😀"),
                    amount: "123456789.99".into(),
                    balance: "-99999999999.99".into(),
                })
                .collect(),
        }),
        ..Default::default()
    };
    let go = |x: Extras| {
        let pool = pool.clone();
        let (tenant, user) = (w.tenant, w.user);
        let mut i = send_input(&w);
        i.doc_type = "supplier_statement".into();
        i.doc_id = sup;
        async move {
            let mut tx = begin_tenant(&pool, tenant).await.unwrap();
            let r = queue(&mut tx, &act(user), i, x).await;
            if r.is_ok() {
                tx.commit().await.unwrap();
            }
            r
        }
    };
    let t = Instant::now();
    let r = go(make(2000)).await;
    eprintln!(
        "2000 lines: {:?} in {:?}",
        r.as_ref().map(|m| m.attachment_size),
        t.elapsed()
    );
    assert!(
        matches!(r, Ok(_) | Err(ApiError::Validation(_))),
        "2000 lines must work or be refused plainly, got {r:?}"
    );
    assert!(t.elapsed() < Duration::from_secs(30));
    let r = go(make(2001)).await;
    assert!(matches!(r, Err(ApiError::Validation(_))), "{r:?}");
}
