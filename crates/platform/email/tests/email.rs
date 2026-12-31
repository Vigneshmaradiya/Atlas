//! E-mailing documents: settings, validation, tenant isolation, delivery through the outbox to a loopback SMTP server,
//! retries, and the permissions the standard roles get.
use atlas_database::begin_tenant;
use atlas_email::{
    get_settings, heartbeat, list, put_settings, queue, send_test, status as worker_status,
    EmailSettingsInput, EmailTestInput, Extras, Letterhead, SendEmailInput, Signer,
};
use atlas_errors::ApiError;
use sqlx::PgPool;
use tokio::net::TcpListener;
use uuid::Uuid;

mod common;
use common::*;

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_queued_mail_is_delivered_once_with_the_document_summary(pool: PgPool) {
    let w = world(&pool, "A").await;
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let fake = fake_smtp(l, false).await;
    configure(&pool, &w, port as i32).await;

    let m = queue_one(&pool, &w).await.unwrap();
    assert_eq!((m.status.as_str(), m.attempts), ("queued", 0));
    work(&pool).await;
    let m = status(&pool, &w).await;
    assert_eq!(
        (m.status.as_str(), m.attempts, m.last_error),
        ("sent", 1, None)
    );
    assert!(m.sent_at.is_some());

    let mails = fake.mails.lock().unwrap().clone();
    assert_eq!(mails.len(), 1);
    let mail = &mails[0];
    assert!(mail.contains("To: orders@supplier.test"), "{mail}");
    assert!(mail.contains("Reply-To: reply@acme.test"), "{mail}");
    assert!(
        mail.contains(&format!("Message-ID: <{}@acme.test>", m.id)),
        "{mail}"
    );
    assert!(mail.contains("Purchase order PO-000001"), "{mail}");
    assert!(mail.contains("Supplier: Supplier One"), "{mail}");
    assert!(mail.contains("1. P1 Bolt: 10 x 12.5 = 125.00"), "{mail}");
    assert!(mail.contains("please confirm."), "{mail}");

    // The outbox event is closed and a second pass sends nothing.
    work(&pool).await;
    assert_eq!(fake.mails.lock().unwrap().len(), 1);
    // The audit entry was written with the queueing, and holds no address.
    let audit: serde_json::Value =
        sqlx::query_scalar("SELECT metadata FROM audit_logs WHERE action = 'email.queued'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!audit.to_string().contains("supplier.test"));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_failed_send_is_retried_and_recovers_when_the_server_comes_back(pool: PgPool) {
    let w = world(&pool, "A").await;
    // Reserve a port, then close it: nothing listens there.
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    drop(l);
    configure(&pool, &w, port as i32).await;
    queue_one(&pool, &w).await.unwrap();

    work(&pool).await; // the pass tries once per event: the failed event waits for the next pass
    let m = status(&pool, &w).await;
    assert_eq!((m.status.as_str(), m.attempts), ("queued", 1));
    assert!(m.last_error.is_some_and(|e| !e.is_empty()));

    let fake = fake_smtp(TcpListener::bind(("127.0.0.1", port)).await.unwrap(), false).await;
    work(&pool).await;
    let m = status(&pool, &w).await;
    assert_eq!(
        (m.status.as_str(), m.attempts, m.last_error),
        ("sent", 2, None)
    );
    assert_eq!(fake.mails.lock().unwrap().len(), 1);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn after_the_last_try_the_mail_is_failed_with_the_error_text(pool: PgPool) {
    let w = world(&pool, "A").await;
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    drop(l);
    configure(&pool, &w, port as i32).await;
    queue_one(&pool, &w).await.unwrap();
    for _ in 0..8 {
        work(&pool).await;
    }
    let m = status(&pool, &w).await;
    assert_eq!(
        (m.status.as_str(), m.attempts),
        ("failed", atlas_email::MAX_ATTEMPTS)
    );
    assert!(m.last_error.is_some());
    // Nothing more is tried.
    work(&pool).await;
    assert_eq!(status(&pool, &w).await.attempts, atlas_email::MAX_ATTEMPTS);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_refusal_by_the_server_is_final_at_once(pool: PgPool) {
    let w = world(&pool, "A").await;
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let _fake = fake_smtp(l, true).await;
    configure(&pool, &w, port as i32).await;
    queue_one(&pool, &w).await.unwrap();
    work(&pool).await;
    let m = status(&pool, &w).await;
    assert_eq!((m.status.as_str(), m.attempts), ("failed", 1));
    assert!(m.last_error.unwrap().contains("550"));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn the_test_mail_reports_the_real_server_answer(pool: PgPool) {
    std::env::set_var("ATLAS_EMAIL_ALLOW_PRIVATE", "1");
    let w = world(&pool, "A").await;
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let fake = fake_smtp(l, false).await;
    configure(&pool, &w, port as i32).await;
    let ok = send_test(
        &pool,
        w.tenant,
        &act(w.user),
        EmailTestInput {
            to: "me@x.test".into(),
        },
    )
    .await
    .unwrap();
    assert!(ok.ok && ok.error.is_none());
    assert!(fake.mails.lock().unwrap()[0].contains("Atlas e-mail test"));

    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let closed = l.local_addr().unwrap().port();
    drop(l);
    configure(&pool, &w, closed as i32).await;
    let bad = send_test(
        &pool,
        w.tenant,
        &act(w.user),
        EmailTestInput {
            to: "me@x.test".into(),
        },
    )
    .await
    .unwrap();
    assert!(!bad.ok && bad.error.is_some_and(|e| !e.is_empty()));
    // The recipient is never defaulted, and a bad one is refused before anything is sent.
    for to in ["me@x.test\r\nBcc: z@x.test", "", "   "] {
        let e = send_test(
            &pool,
            w.tenant,
            &act(w.user),
            EmailTestInput { to: to.into() },
        )
        .await
        .unwrap_err();
        assert!(
            matches!(&e, atlas_errors::ApiError::Invalid { field, .. } if field == "to"),
            "{to:?}: {e:?}"
        );
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn line_breaks_and_bad_recipients_are_refused(pool: PgPool) {
    let w = world(&pool, "A").await;
    configure(&pool, &w, 2525).await;
    let try_with = |f: fn(&mut SendEmailInput)| {
        let (pool, w) = (pool.clone(), &w);
        async move {
            let mut i = send_input(w);
            f(&mut i);
            let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
            queue(&mut tx, &act(w.user), i, Extras::default()).await
        }
    };
    let cases: [fn(&mut SendEmailInput); 8] = [
        |i| i.to = vec!["a@x.test\r\nBcc: evil@x.test".into()],
        |i| i.to = vec!["a@x.test\nBcc: evil@x.test".into()],
        |i| i.cc = vec!["a@x.test\r\n".into()],
        |i| i.to = vec!["a@x.test, b@x.test".into()],
        |i| i.subject = "Hi\r\nBcc: evil@x.test".into(),
        |i| i.to = vec![],
        |i| i.to = (0..6).map(|n| format!("a{n}@x.test")).collect(),
        |i| i.message = "x".repeat(10_001),
    ];
    for (n, f) in cases.into_iter().enumerate() {
        assert!(
            matches!(try_with(f).await, Err(ApiError::Validation(_))),
            "case {n}"
        );
    }
    // The database refuses it too, should any path skip the checks.
    let r = sqlx::query("INSERT INTO email_messages (tenant_id, purchase_order_id, doc_number, to_addresses, subject, body, created_by) VALUES ($1, $2, 'PO', ARRAY['a@x.test'], E'Hi\\r\\nBcc: x', 'b', $3)")
        .bind(w.tenant).bind(w.po).bind(w.user).execute(&pool).await;
    assert!(r.is_err());
    let r = sqlx::query("INSERT INTO email_messages (tenant_id, purchase_order_id, doc_number, to_addresses, subject, body, created_by) VALUES ($1, $2, 'PO', ARRAY[E'a@x.test\\r\\nBcc: x@x.test'], 'S', 'b', $3)")
        .bind(w.tenant).bind(w.po).bind(w.user).execute(&pool).await;
    assert!(r.is_err());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn mail_needs_setup_and_respects_the_hourly_limit(pool: PgPool) {
    let w = world(&pool, "A").await;
    assert!(matches!(
        queue_one(&pool, &w).await,
        Err(ApiError::Conflict(_))
    ));
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let mut i = input("127.0.0.1", 2525, true);
    i.user_hourly_limit = 2;
    put_settings(&mut tx, &act(w.user), i).await.unwrap();
    tx.commit().await.unwrap();
    queue_one(&pool, &w).await.unwrap();
    queue_one(&pool, &w).await.unwrap();
    assert!(matches!(
        queue_one(&pool, &w).await,
        Err(ApiError::RateLimited(1..=3600))
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn settings_never_return_the_password_and_keep_it_when_blank(pool: PgPool) {
    set_key();
    let w = world(&pool, "A").await;
    let save = |f: fn(&mut EmailSettingsInput)| {
        let (pool, w) = (pool.clone(), &w);
        async move {
            let mut i = input("smtp.example.com", 587, false);
            i.security = "starttls".into();
            i.username = Some("acme".into());
            f(&mut i);
            let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
            let r = put_settings(&mut tx, &act(w.user), i).await;
            tx.commit().await.unwrap();
            r
        }
    };
    let s = save(|i| i.password = Some("s3cret-pw".into()))
        .await
        .unwrap();
    assert!(s.password_set);
    assert!(!serde_json::to_string(&s).unwrap().contains("s3cret-pw"));
    let stored = |pool: PgPool| async move {
        sqlx::query_scalar::<_, Option<String>>("SELECT password FROM email_settings")
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    // Stored sealed, never as typed; a blank password keeps it.
    let sealed = stored(pool.clone()).await.unwrap();
    assert!(sealed.starts_with("v1:") && !sealed.contains("s3cret-pw"));
    save(|i| i.password = Some(String::new())).await.unwrap();
    assert_eq!(stored(pool.clone()).await.as_deref(), Some(sealed.as_str()));
    save(|i| i.username = None).await.unwrap();
    assert_eq!(stored(pool.clone()).await, None);
    // The password is in no audit entry.
    let audit: Vec<String> = sqlx::query_scalar(
        "SELECT metadata::text FROM audit_logs WHERE action = 'email.settings_updated'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(audit.len() == 3 && audit.iter().all(|a| !a.contains("s3cret")));
    // Unencrypted mail only for this machine; bad addresses and ports are refused.
    assert!(save(|i| i.security = "none".into()).await.is_err());
    assert!(save(|i| i.port = 0).await.is_err());
    assert!(
        save(|i| i.from_address = "x@y.test\r\nBcc: z@y.test".into())
            .await
            .is_err()
    );
    assert!(save(|i| i.from_name = Some("A\r\nBcc: z@y.test".into()))
        .await
        .is_err());
    assert!(save(|i| i.reply_to = Some("not an address".into()))
        .await
        .is_err());
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(get_settings(&mut tx).await.unwrap().password_set.eq(&false));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn tenants_cannot_see_or_reference_each_others_mail(pool: PgPool) {
    let (a, b) = (world(&pool, "A").await, world(&pool, "B").await);
    configure(&pool, &a, 2525).await;
    configure(&pool, &b, 2525).await;
    queue_one(&pool, &a).await.unwrap();

    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert!(list(&mut tx, None, 100).await.unwrap().is_empty());
    let seen: i64 = sqlx::query_scalar("SELECT count(*) FROM email_messages")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let attempts: i64 = sqlx::query_scalar("SELECT count(*) FROM email_attempts")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!((seen, attempts), (0, 0));
    assert_eq!(
        get_settings(&mut tx).await.unwrap().from_address,
        "orders@acme.test"
    ); // its own, not A's rows
       // B cannot mail A's purchase order: it does not exist for B.
    let mut i = send_input(&a);
    i.doc_id = a.po;
    assert!(matches!(
        queue(&mut tx, &act(b.user), i, Extras::default()).await,
        Err(ApiError::NotFound(_))
    ));
    drop(tx);
    // The composite foreign key stops a row that points across tenants, even for the table owner.
    let r = sqlx::query("INSERT INTO email_messages (tenant_id, purchase_order_id, doc_number, to_addresses, subject, body, created_by) VALUES ($1, $2, 'PO', ARRAY['a@x.test'], 'S', 'b', $3)")
        .bind(b.tenant).bind(a.po).bind(b.user).execute(&pool).await;
    assert!(r.is_err());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn the_log_is_append_only_for_the_app_role(pool: PgPool) {
    let w = world(&pool, "A").await;
    configure(&pool, &w, 2525).await;
    queue_one(&pool, &w).await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    for sql in [
        "UPDATE email_messages SET subject = 'x'",
        "DELETE FROM email_messages",
        "UPDATE email_attempts SET outcome = 'sent'",
        "DELETE FROM email_attempts",
    ] {
        let mut sp = sqlx::Connection::begin(&mut *tx).await.unwrap();
        assert!(sqlx::query(sql).execute(&mut *sp).await.is_err(), "{sql}");
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn standard_roles_get_the_permissions_the_brief_names(pool: PgPool) {
    let w = world(&pool, "A").await;
    sqlx::query("SELECT atlas_seed_standard_roles($1)")
        .bind(w.tenant)
        .execute(&pool)
        .await
        .unwrap();
    let has = |role: &'static str, perm: &'static str| {
        let (pool, t) = (pool.clone(), w.tenant);
        async move {
            sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM role_permissions rp JOIN roles r ON r.id = rp.role_id WHERE r.tenant_id = $1 AND r.name = $2 AND rp.permission_code = $3)")
                .bind(t).bind(role).bind(perm).fetch_one(&pool).await.unwrap()
        }
    };
    for role in ["admin", "buyer", "sales_clerk", "accountant", "viewer"] {
        assert!(has(role, "email.send").await, "{role}");
    }
    assert!(has("admin", "email.manage").await);
    for role in [
        "buyer",
        "sales_clerk",
        "accountant",
        "viewer",
        "approver",
        "storekeeper",
    ] {
        assert!(!has(role, "email.manage").await, "{role}");
    }
}

/// The part of a captured mail that follows the first header block of the part naming `needle`.
fn part<'a>(mail: &'a str, needle: &str) -> &'a str {
    let at = mail
        .find(needle)
        .unwrap_or_else(|| panic!("no {needle} in {mail}"));
    &mail[at..]
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn the_pdf_is_stored_with_the_message_and_arrives_as_an_attachment(pool: PgPool) {
    let w = world(&pool, "A").await;
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let fake = fake_smtp(l, false).await;
    configure(&pool, &w, port as i32).await;
    let m = queue_one(&pool, &w).await.unwrap();
    assert_eq!(
        m.attachment_name.as_deref(),
        Some("Purchase-order-PO-000001.pdf")
    );
    let stored: Vec<u8> = sqlx::query_scalar("SELECT bytes FROM email_attachments")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(stored.starts_with(b"%PDF"));
    assert_eq!(m.attachment_size, Some(stored.len() as i32));

    // The document changing afterwards does not change what is sent (the stored bytes are what the worker reads).
    sqlx::query("UPDATE purchase_order_lines SET unit_price = 99")
        .execute(&pool)
        .await
        .unwrap();
    work(&pool).await;
    let mail = fake.mails.lock().unwrap()[0].clone();
    assert!(mail.contains("Content-Type: multipart/mixed"), "{mail}");
    assert!(mail.contains("Content-Type: text/plain"), "{mail}");
    assert!(mail.contains("Content-Type: application/pdf"), "{mail}");
    assert!(
        mail.contains("filename=\"Purchase-order-PO-000001.pdf\""),
        "{mail}"
    );
    // The text summary stays the readable part, and the attachment is base64 of "%PDF-".
    assert!(mail.contains("1. P1 Bolt: 10 x 12.5 = 125.00"), "{mail}");
    assert!(part(&mail, "application/pdf").contains("JVBERi0"), "{mail}");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn without_the_checkbox_the_mail_is_plain_text_with_no_attachment(pool: PgPool) {
    let w = world(&pool, "A").await;
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = l.local_addr().unwrap().port();
    let fake = fake_smtp(l, false).await;
    configure(&pool, &w, port as i32).await;
    let mut i = send_input(&w);
    i.attach_pdf = false;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let m = queue(&mut tx, &act(w.user), i, Extras::default())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!((m.attachment_name, m.attachment_size), (None, None));
    work(&pool).await;
    let mail = fake.mails.lock().unwrap()[0].clone();
    assert!(
        !mail.contains("application/pdf") && !mail.contains("multipart"),
        "{mail}"
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_signer_with_a_picture_and_a_letterhead_do_not_stop_the_mail(pool: PgPool) {
    let w = world(&pool, "A").await;
    configure(&pool, &w, 2525).await;
    let png: Vec<u8> = vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x38,
        0x21, 0x27, 0xF7, 0x1F, 0x00, 0x04, 0xBA, 0x02, 0x04, 0x3E, 0x57, 0x1F, 0xC7, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    let x = Extras {
        letterhead: Some(Letterhead {
            name: "Acme Traders".into(),
            address: vec!["1 Main Road".into(), "Chennai".into()],
            accent: "#aa3300".into(),
            logo: Some(png.clone()),
            ..Default::default()
        }),
        signers: vec![Signer {
            action: "prepared".into(),
            name: "Zoë Ñandú".into(),
            roles: vec!["buyer".into()],
            at: chrono::Utc::now(),
            image: Some(png),
        }],
        statement: None,
    };
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let m = queue(&mut tx, &act(w.user), send_input(&w), x)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(m.attachment_size.unwrap() > 1000);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_document_with_too_many_lines_is_refused_clearly_and_the_database_caps_the_size(
    pool: PgPool,
) {
    let w = world(&pool, "A").await;
    configure(&pool, &w, 2525).await;
    sqlx::query("INSERT INTO products (tenant_id, sku, name, uom_id) SELECT pr.tenant_id, 'X' || g, 'Item ' || g, pr.uom_id FROM products pr, generate_series(2, 2100) g WHERE pr.sku = 'P1'")
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO purchase_order_lines (tenant_id, purchase_order_id, line_no, product_id, quantity, unit_price, uom_id, base_quantity)
                 SELECT tenant_id, $1, row_number() OVER (ORDER BY sku) + 1, id, 1, 1, uom_id, 1 FROM products WHERE sku LIKE 'X%'")
        .bind(w.po).execute(&pool).await.unwrap();
    let Err(ApiError::Validation(m)) = queue_one(&pool, &w).await else {
        panic!("expected a refusal")
    };
    assert!(m.contains("more than 2000 lines"), "{m}");
    // Without the PDF the same document can be mailed.
    let mut i = send_input(&w);
    i.attach_pdf = false;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    queue(&mut tx, &act(w.user), i, Extras::default())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // 5 MB is the most the table accepts, and the name cannot carry a line break.
    let id: Uuid = sqlx::query_scalar("SELECT id FROM email_messages")
        .fetch_one(&pool)
        .await
        .unwrap();
    let ins = |name: &'static str, n: i32| {
        let (pool, tenant) = (pool.clone(), w.tenant);
        async move {
            sqlx::query("INSERT INTO email_attachments (tenant_id, message_id, file_name, content_type, size_bytes, bytes) VALUES ($1, $2, $3, 'application/pdf', $4, decode(repeat('00', $4), 'hex'))")
                .bind(tenant).bind(id).bind(name).bind(n).execute(&pool).await
        }
    };
    assert!(ins("a.pdf", 5_242_881).await.is_err());
    assert!(ins("a\r\nBcc: x.pdf", 10).await.is_err());
    assert!(ins("a.pdf", 5_242_880).await.is_ok());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn attachments_are_tenant_scoped_and_append_only(pool: PgPool) {
    let a = world(&pool, "A").await;
    let b = world(&pool, "B").await;
    configure(&pool, &a, 2525).await;
    queue_one(&pool, &a).await.unwrap();
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM email_attachments")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 0);
    assert!(list(&mut tx, None, 10).await.unwrap().is_empty());
    drop(tx);
    let can = |p: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, bool>(
                "SELECT has_table_privilege('atlas_app', 'email_attachments', $1)",
            )
            .bind(p)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    assert!(can("INSERT").await && can("SELECT").await);
    assert!(!can("UPDATE").await && !can("DELETE").await);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn the_screens_warn_only_while_mail_waits_and_no_worker_has_drained(pool: PgPool) {
    let w = world(&pool, "A").await;
    configure(&pool, &w, 2525).await;
    let waiting = || {
        let (pool, t) = (pool.clone(), w.tenant);
        async move {
            worker_status(&mut begin_tenant(&pool, t).await.unwrap())
                .await
                .unwrap()
                .worker_waiting
        }
    };
    assert!(!waiting().await, "nothing queued");
    queue_one(&pool, &w).await.unwrap();
    assert!(waiting().await, "queued and no worker has ever run");
    heartbeat(&pool).await.unwrap();
    assert!(!waiting().await, "a worker just looked");
    sqlx::query("UPDATE worker_heartbeat SET last_drain_at = now() - interval '5 minutes'")
        .execute(&pool)
        .await
        .unwrap();
    assert!(waiting().await, "a worker stopped five minutes ago");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn the_password_is_sealed_at_rest_never_returned_and_used_to_log_in(pool: PgPool) {
    set_key();
    let w = world(&pool, "A").await;
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = i32::from(l.local_addr().unwrap().port());
    let fake = fake_smtp(l, false).await;
    let mut i = input("127.0.0.1", port, true);
    i.username = Some("acme".into());
    i.password = Some("s3cret-pw".into());
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let s = put_settings(&mut tx, &act(w.user), i).await.unwrap();
    tx.commit().await.unwrap();
    assert!(s.password_set && s.secrets_key_configured);
    assert!(!serde_json::to_string(&s).unwrap().contains("s3cret-pw"));
    let (stored, sealed): (String, bool) =
        sqlx::query_as("SELECT password, password_sealed FROM email_settings")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(sealed && stored.starts_with("v1:") && !stored.contains("s3cret-pw"));
    // The worker opens it: the server saw the real login, and the mail went out.
    queue_one(&pool, &w).await.unwrap();
    work(&pool).await;
    assert_eq!(status(&pool, &w).await.status, "sent");
    assert_eq!(
        *fake.auths.lock().unwrap(),
        vec![format!("AUTH PLAIN {}", plain_login("acme", "s3cret-pw"))]
    );
    // It is in no audit entry.
    let audit: Vec<String> = sqlx::query_scalar("SELECT metadata::text FROM audit_logs")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert!(audit
        .iter()
        .all(|a| !a.contains("s3cret") && !a.contains("v1:")));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn an_old_plaintext_password_still_works_and_is_sealed_on_first_use(pool: PgPool) {
    set_key();
    let w = world(&pool, "A").await;
    // Looks like a sealed value on purpose: the flag, not the prefix, says what is stored.
    let old = "v1:old-plain-pw";
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = i32::from(l.local_addr().unwrap().port());
    let fake = fake_smtp(l, false).await;
    configure(&pool, &w, port).await;
    sqlx::query(
        "UPDATE email_settings SET username = 'acme', password = $1, password_sealed = false",
    )
    .bind(old)
    .execute(&pool)
    .await
    .unwrap();
    queue_one(&pool, &w).await.unwrap();
    work(&pool).await;
    assert_eq!(status(&pool, &w).await.status, "sent");
    assert_eq!(
        *fake.auths.lock().unwrap(),
        vec![format!("AUTH PLAIN {}", plain_login("acme", old))]
    );
    // The first delivery sealed it (with an audit entry that has no password), and it still opens to the same text.
    let (stored, sealed): (String, bool) =
        sqlx::query_as("SELECT password, password_sealed FROM email_settings")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(sealed && stored != old);
    assert_eq!(
        atlas_ai::Vault::from_hex(KEY)
            .unwrap()
            .open(w.tenant, &stored)
            .unwrap(),
        old
    );
    let audit: Vec<String> = sqlx::query_scalar(
        "SELECT metadata::text FROM audit_logs WHERE action = 'email.password_sealed'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(audit, vec!["{}".to_string()]);
    // A second mail works with the sealed value.
    queue_one(&pool, &w).await.unwrap();
    work(&pool).await;
    assert_eq!(fake.auths.lock().unwrap().len(), 2);
    // A sealed value copied to another organisation does not open there.
    assert!(atlas_ai::Vault::from_hex(KEY)
        .unwrap()
        .open(Uuid::new_v4(), &stored)
        .is_err());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn saving_the_settings_seals_an_old_password_it_keeps(pool: PgPool) {
    set_key();
    let w = world(&pool, "A").await;
    let mut i = input("127.0.0.1", 2525, true);
    i.username = Some("acme".into());
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    put_settings(&mut tx, &act(w.user), i).await.unwrap();
    tx.commit().await.unwrap();
    sqlx::query("UPDATE email_settings SET password = 'old-pw', password_sealed = false")
        .execute(&pool)
        .await
        .unwrap();
    let mut i = input("127.0.0.1", 2525, true);
    i.username = Some("acme".into()); // no new password: keep the old one
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(
        put_settings(&mut tx, &act(w.user), i)
            .await
            .unwrap()
            .password_set
    );
    tx.commit().await.unwrap();
    let (stored, sealed): (String, bool) =
        sqlx::query_as("SELECT password, password_sealed FROM email_settings")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(sealed);
    assert_eq!(
        atlas_ai::Vault::from_hex(KEY)
            .unwrap()
            .open(w.tenant, &stored)
            .unwrap(),
        "old-pw"
    );
}

async fn start_fake(pool: &PgPool, w: &W) -> Fake {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = i32::from(l.local_addr().unwrap().port());
    let fake = fake_smtp(l, false).await;
    configure(pool, w, port).await;
    fake
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_mail_can_be_sent_again_with_the_same_content_and_pdf(pool: PgPool) {
    let w = world(&pool, "A").await;
    let fake = start_fake(&pool, &w).await;
    let first = queue_one(&pool, &w).await.unwrap();
    let again = |pool: PgPool, user: Uuid, id: Uuid, tenant: Uuid| async move {
        let mut tx = begin_tenant(&pool, tenant).await.unwrap();
        let r = atlas_email::resend(&mut tx, &act(user), id).await;
        tx.commit().await.unwrap();
        r
    };
    // Still waiting for the worker: not sent again yet.
    assert!(matches!(
        again(pool.clone(), w.user, first.id, w.tenant).await,
        Err(ApiError::Conflict(_))
    ));
    work(&pool).await;
    assert_eq!(status(&pool, &w).await.status, "sent");

    let second = again(pool.clone(), w.user, first.id, w.tenant)
        .await
        .unwrap();
    assert_ne!(second.id, first.id);
    assert_eq!(second.status, "queued");
    assert_eq!(
        (
            &second.to_addresses,
            &second.cc_addresses,
            &second.subject,
            &second.doc_number,
            &second.doc_type,
            second.doc_id
        ),
        (
            &first.to_addresses,
            &first.cc_addresses,
            &first.subject,
            &first.doc_number,
            &first.doc_type,
            first.doc_id
        )
    );
    assert_eq!(
        (&second.attachment_name, second.attachment_size),
        (&first.attachment_name, first.attachment_size)
    );
    let same: bool = sqlx::query_scalar(
        "SELECT (SELECT body FROM email_messages WHERE id = $1) = (SELECT body FROM email_messages WHERE id = $2)
            AND (SELECT bytes FROM email_attachments WHERE message_id = $1) = (SELECT bytes FROM email_attachments WHERE message_id = $2)",
    )
    .bind(first.id)
    .bind(second.id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(same, "same text and same PDF bytes");
    work(&pool).await;
    assert_eq!(fake.mails.lock().unwrap().len(), 2);
    // Audited, and the audit entry says where it came from.
    let from: Vec<String> = sqlx::query_scalar(
        "SELECT metadata->>'resent_from' FROM audit_logs WHERE action = 'email.queued' AND metadata->>'resent_from' IS NOT NULL",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(from, vec![first.id.to_string()]);

    // Another organisation cannot see the message, so cannot send it again.
    let b = world(&pool, "B").await;
    configure(&pool, &b, 1).await;
    assert!(matches!(
        again(pool.clone(), b.user, first.id, b.tenant).await,
        Err(ApiError::NotFound(_))
    ));
    // With e-mail switched off nothing is queued.
    sqlx::query("UPDATE email_settings SET enabled = false WHERE tenant_id = $1")
        .bind(w.tenant)
        .execute(&pool)
        .await
        .unwrap();
    assert!(matches!(
        again(pool.clone(), w.user, first.id, w.tenant).await,
        Err(ApiError::Conflict(_))
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_failed_mail_can_be_sent_again(pool: PgPool) {
    let w = world(&pool, "A").await;
    // Nothing listens on the port: the mail ends up failed after its tries.
    configure(&pool, &w, 1).await;
    let first = queue_one(&pool, &w).await.unwrap();
    for _ in 0..atlas_email::MAX_ATTEMPTS {
        work(&pool).await;
    }
    assert_eq!(status(&pool, &w).await.status, "failed");
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let second = atlas_email::resend(&mut tx, &act(w.user), first.id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        (second.status.as_str(), second.subject),
        ("queued", first.subject)
    );
}

fn statement(closing: &str) -> atlas_email::StatementData {
    atlas_email::StatementData {
        currency: "INR".into(),
        from: "2026-01-01".into(),
        to: "2026-12-23".into(),
        opening: "100.00".into(),
        closing: closing.into(),
        lines: vec![
            atlas_email::StatementLine {
                date: "2026-02-01".into(),
                kind: "invoice".into(),
                number: "SINV-000001".into(),
                reference: Some("INV/77".into()),
                amount: "250.00".into(),
                balance: "350.00".into(),
            },
            atlas_email::StatementLine {
                date: "2026-03-01".into(),
                kind: "payment".into(),
                number: "PAY-000001".into(),
                reference: None,
                amount: "-100.00".into(),
                balance: closing.into(),
            },
        ],
    }
}

async fn supplier_of(pool: &PgPool, w: &W) -> Uuid {
    sqlx::query_scalar("SELECT id FROM suppliers WHERE tenant_id = $1")
        .bind(w.tenant)
        .fetch_one(pool)
        .await
        .unwrap()
}

fn statement_input(w: &W, sup: Uuid) -> SendEmailInput {
    let mut i = send_input(w);
    i.doc_type = "supplier_statement".into();
    i.doc_id = sup;
    i.subject = "Statement".into();
    i
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_supplier_statement_is_mailed_with_a_pdf_and_listed_under_the_supplier(pool: PgPool) {
    let w = world(&pool, "A").await;
    let fake = start_fake(&pool, &w).await;
    let sup = supplier_of(&pool, &w).await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let x = Extras {
        statement: Some(statement("250.00")),
        ..Default::default()
    };
    let m = queue(&mut tx, &act(w.user), statement_input(&w, sup), x)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!((m.doc_type.as_str(), m.doc_id), ("supplier_statement", sup));
    assert_eq!(
        m.attachment_name.as_deref(),
        Some("Supplier-statement-INR-2026-01-01-to-2026-12-23.pdf")
    );
    work(&pool).await;
    let mails = fake.mails.lock().unwrap().clone();
    assert_eq!(mails.len(), 1);
    assert!(
        mails[0].contains("Content-Type: application/pdf")
            && mails[0].contains("Closing balance: 250.00 INR")
    );
    assert!(mails[0].contains("SINV-000001 (INV/77)"), "{}", mails[0]);
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let l = list(&mut tx, Some(("supplier_statement", sup)), 10)
        .await
        .unwrap();
    assert_eq!((l.len(), l[0].status.as_str()), (1, "sent"));
    assert_eq!(
        atlas_email::spec("supplier_statement").unwrap().read,
        "finance.read"
    );
    // Without the period it is refused, and nothing is queued.
    let r = queue(
        &mut tx,
        &act(w.user),
        statement_input(&w, sup),
        Extras::default(),
    )
    .await;
    assert!(matches!(r, Err(ApiError::Validation(_))));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn another_organisations_supplier_cannot_be_mailed(pool: PgPool) {
    let (a, b) = (world(&pool, "A").await, world(&pool, "B").await);
    configure(&pool, &b, 2525).await;
    let sup_a = supplier_of(&pool, &a).await;
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    let x = Extras {
        statement: Some(statement("250.00")),
        ..Default::default()
    };
    let r = queue(&mut tx, &act(b.user), statement_input(&b, sup_a), x).await;
    assert!(matches!(r, Err(ApiError::NotFound(_))), "{r:?}");
    drop(tx);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM email_messages")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    // The composite key stops a row pointing at A's supplier from B, even for the table owner.
    let r = sqlx::query("INSERT INTO email_messages (tenant_id, supplier_id, doc_number, to_addresses, subject, body, created_by) VALUES ($1, $2, 'S', ARRAY['a@x.test'], 'S', 'b', $3)")
        .bind(b.tenant).bind(sup_a).bind(b.user).execute(&pool).await;
    assert!(r.is_err());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn the_dialog_names_characters_the_pdf_font_cannot_draw(pool: PgPool) {
    let w = world(&pool, "A").await;
    let ctx = |pool: PgPool, tenant: Uuid, po: Uuid| async move {
        let mut tx = begin_tenant(&pool, tenant).await.unwrap();
        atlas_email::context(&mut tx, "purchase_order", po, Extras::default())
            .await
            .unwrap()
    };
    // Latin, accents and the rupee sign: nothing to warn about.
    sqlx::query("UPDATE suppliers SET name = 'Zoë Müller & Søn ₹'")
        .execute(&pool)
        .await
        .unwrap();
    assert!(ctx(pool.clone(), w.tenant, w.po)
        .await
        .unsupported_characters
        .is_empty());
    // A Devanagari supplier name prints as "?" in the PDF: the warning names the characters.
    sqlx::query("UPDATE suppliers SET name = 'श्री राम Traders'")
        .execute(&pool)
        .await
        .unwrap();
    let c = ctx(pool.clone(), w.tenant, w.po).await;
    for ch in ["श", "र", "म"] {
        assert!(
            c.unsupported_characters.contains(&ch.to_string()),
            "{ch} in {:?}",
            c.unsupported_characters
        );
    }
    assert!(!c
        .unsupported_characters
        .iter()
        .any(|x| x == "T" || x == " "));
    // The mail itself still goes out: the name is in the text, only the PDF shows "?".
    let fake = start_fake(&pool, &w).await;
    queue_one(&pool, &w).await.unwrap();
    work(&pool).await;
    assert_eq!(fake.mails.lock().unwrap().len(), 1);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_statement_currency_is_three_letters_and_a_long_one_is_a_422_not_a_500(pool: PgPool) {
    let w = world(&pool, "A").await;
    let _fake = start_fake(&pool, &w).await;
    let sup = supplier_of(&pool, &w).await;
    for (currency, ok) in [
        ("inr", true),
        ("INR", true),
        ("X".repeat(40).as_str(), false),
        ("IN", false),
        ("I2R", false),
        ("", false),
        ("रुप", false),
    ] {
        let mut s = statement("1.00");
        s.currency = currency.into();
        let x = Extras {
            statement: Some(s),
            ..Default::default()
        };
        let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
        let r = queue(&mut tx, &act(w.user), statement_input(&w, sup), x).await;
        match (ok, &r) {
            (true, Ok(m)) => assert!(m.doc_number.starts_with("INR "), "{}", m.doc_number),
            (false, Err(ApiError::Validation(_))) => {}
            _ => panic!("{currency:?}: {r:?}"),
        }
        if r.is_ok() {
            tx.commit().await.unwrap();
        }
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_document_log_is_filtered_by_its_own_type_so_one_type_cannot_read_anothers(pool: PgPool) {
    let w = world(&pool, "A").await;
    let _fake = start_fake(&pool, &w).await;
    let sup = supplier_of(&pool, &w).await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let x = Extras {
        statement: Some(statement("1.00")),
        ..Default::default()
    };
    queue(&mut tx, &act(w.user), statement_input(&w, sup), x)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    // The statement log under its own type, but nothing when the supplier's id is asked for as a purchase order or any other type.
    assert_eq!(
        list(&mut tx, Some(("supplier_statement", sup)), 10)
            .await
            .unwrap()
            .len(),
        1
    );
    for t in [
        "purchase_order",
        "quotation",
        "sales_order",
        "customer_invoice",
    ] {
        assert!(
            list(&mut tx, Some((t, sup)), 10).await.unwrap().is_empty(),
            "{t}"
        );
    }
    assert!(matches!(
        list(&mut tx, Some(("journal", sup)), 10).await,
        Err(ApiError::Validation(_))
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_password_that_cannot_be_sealed_does_not_stall_the_mail(pool: PgPool) {
    set_key();
    let w = world(&pool, "A").await;
    let fake = start_fake(&pool, &w).await;
    sqlx::query(
        "UPDATE email_settings SET username = 'acme', password = 'old-pw', password_sealed = false",
    )
    .execute(&pool)
    .await
    .unwrap();
    // Any write of a sealed (longer) value now fails: the old password must still be used, and sealing is retried later.
    sqlx::query("ALTER TABLE email_settings ADD CONSTRAINT too_short CHECK (length(password) <= 20) NOT VALID")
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
    assert!(!sealed);
    sqlx::query("ALTER TABLE email_settings DROP CONSTRAINT too_short")
        .execute(&pool)
        .await
        .unwrap();
    queue_one(&pool, &w).await.unwrap();
    work(&pool).await;
    let sealed: bool = sqlx::query_scalar("SELECT password_sealed FROM email_settings")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(sealed, "sealed on a later use");
}
