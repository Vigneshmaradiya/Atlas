//! E-mailing documents: settings, validation, tenant isolation, delivery through the outbox to a loopback SMTP server,
//! retries, and the permissions the standard roles get.
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_email::{
    get_settings, heartbeat, list, put_settings, queue, send_test, status as worker_status,
    EmailSettingsInput, EmailTestInput, Extras, Letterhead, SendEmailInput, Signer,
};
use atlas_errors::ApiError;
use atlas_reliability::drain_after;
use sqlx::PgPool;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use uuid::Uuid;

/// A tiny SMTP server on a loopback port: accepts every mail (or refuses recipients with 550) and keeps what it received.
#[derive(Clone, Default)]
struct Fake {
    mails: Arc<Mutex<Vec<String>>>,
}

async fn fake_smtp(listener: TcpListener, refuse: bool) -> Fake {
    let fake = Fake::default();
    let keep = fake.clone();
    tokio::spawn(async move {
        loop {
            let Ok((s, _)) = listener.accept().await else {
                return;
            };
            let keep = keep.clone();
            tokio::spawn(async move {
                let (r, mut w) = s.into_split();
                let mut r = BufReader::new(r);
                let _ = w.write_all(b"220 fake ESMTP\r\n").await;
                let (mut line, mut data, mut in_data) = (String::new(), String::new(), false);
                loop {
                    line.clear();
                    if r.read_line(&mut line).await.unwrap_or(0) == 0 {
                        return;
                    }
                    if in_data {
                        if line == ".\r\n" {
                            in_data = false;
                            keep.mails.lock().unwrap().push(std::mem::take(&mut data));
                            let _ = w.write_all(b"250 queued\r\n").await;
                        } else {
                            data += &line;
                        }
                        continue;
                    }
                    let up = line.to_ascii_uppercase();
                    let reply: &[u8] = if up.starts_with("EHLO") {
                        b"250-fake\r\n250 8BITMIME\r\n"
                    } else if up.starts_with("RCPT") && refuse {
                        b"550 5.1.1 no such user\r\n"
                    } else if up.starts_with("DATA") {
                        in_data = true;
                        b"354 go on\r\n"
                    } else if up.starts_with("QUIT") {
                        let _ = w.write_all(b"221 bye\r\n").await;
                        return;
                    } else {
                        b"250 ok\r\n"
                    };
                    let _ = w.write_all(reply).await;
                }
            });
        }
    });
    fake
}

struct W {
    tenant: Uuid,
    user: Uuid,
    po: Uuid,
}

fn act(u: Uuid) -> Actor<'static> {
    Actor {
        user_id: u,
        request_id: "t",
    }
}

/// A tenant with a user and one purchase order (raw inserts as the table owner), e-mail not yet set up.
async fn world(pool: &PgPool, name: &str) -> W {
    let q = |s: &'static str| sqlx::query_scalar::<_, Uuid>(s);
    let tenant = q("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap();
    let user = q("INSERT INTO users (tenant_id, issuer, subject, email) VALUES ($1, 'iss', $2, $3) RETURNING id")
        .bind(tenant).bind(name).bind(format!("u@{name}.test")).fetch_one(pool).await.unwrap();
    let co = q("INSERT INTO companies (tenant_id, name) VALUES ($1, 'Co') RETURNING id")
        .bind(tenant)
        .fetch_one(pool)
        .await
        .unwrap();
    let wh = q("INSERT INTO warehouses (tenant_id, company_id, code, name) VALUES ($1, $2, 'MAIN', 'Main') RETURNING id").bind(tenant).bind(co).fetch_one(pool).await.unwrap();
    let sup = q("INSERT INTO suppliers (tenant_id, code, name, email) VALUES ($1, 'S1', 'Supplier One', 'orders@supplier.test') RETURNING id").bind(tenant).fetch_one(pool).await.unwrap();
    let uom = q(
        "INSERT INTO units_of_measure (tenant_id, code, name) VALUES ($1, 'KG', 'Kg') RETURNING id",
    )
    .bind(tenant)
    .fetch_one(pool)
    .await
    .unwrap();
    let prod = q("INSERT INTO products (tenant_id, sku, name, uom_id) VALUES ($1, 'P1', 'Bolt', $2) RETURNING id").bind(tenant).bind(uom).fetch_one(pool).await.unwrap();
    let po = q("INSERT INTO purchase_orders (tenant_id, number, company_id, supplier_id, warehouse_id, created_by) VALUES ($1, 'PO-000001', $2, $3, $4, $5) RETURNING id")
        .bind(tenant).bind(co).bind(sup).bind(wh).bind(user).fetch_one(pool).await.unwrap();
    sqlx::query("INSERT INTO purchase_order_lines (tenant_id, purchase_order_id, line_no, product_id, quantity, unit_price, uom_id, base_quantity) VALUES ($1, $2, 1, $3, 10, 12.5, $4, 10)")
        .bind(tenant).bind(po).bind(prod).bind(uom).execute(pool).await.unwrap();
    W { tenant, user, po }
}

fn input(host: &str, port: i32, enabled: bool) -> EmailSettingsInput {
    EmailSettingsInput {
        enabled,
        host: host.into(),
        port,
        security: "none".into(),
        username: None,
        password: None,
        from_name: Some("Acme Orders".into()),
        from_address: "orders@acme.test".into(),
        reply_to: Some("reply@acme.test".into()),
        user_hourly_limit: 20,
    }
}

async fn configure(pool: &PgPool, w: &W, port: i32) {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    put_settings(&mut tx, &act(w.user), input("127.0.0.1", port, true))
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

fn send_input(w: &W) -> SendEmailInput {
    SendEmailInput {
        doc_type: "purchase_order".into(),
        doc_id: w.po,
        to: vec!["orders@supplier.test".into()],
        cc: vec![],
        subject: "Purchase order PO-000001".into(),
        message: "Hello,\n\nplease confirm.".into(),
        attach_pdf: true,
    }
}

async fn queue_one(pool: &PgPool, w: &W) -> Result<atlas_email::EmailMessage, ApiError> {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let out = queue(&mut tx, &act(w.user), send_input(w), Extras::default()).await?;
    tx.commit().await.unwrap();
    Ok(out)
}

/// One worker pass the way the worker binary does it (no waiting between tries).
async fn work(pool: &PgPool) {
    std::env::set_var("ATLAS_EMAIL_ALLOW_PRIVATE", "1");
    drain_after(
        pool,
        10,
        atlas_email::MAX_ATTEMPTS,
        |_| 0,
        |e| async move {
            assert_eq!(e.event_type, "email.send");
            atlas_email::deliver(pool, &e).await
        },
    )
    .await
    .unwrap();
}

async fn status(pool: &PgPool, w: &W) -> atlas_email::EmailMessage {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    list(&mut tx, Some(w.po), 10).await.unwrap().remove(0)
}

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
    assert!(send_test(
        &pool,
        w.tenant,
        &act(w.user),
        EmailTestInput {
            to: "me@x.test\r\nBcc: z@x.test".into()
        }
    )
    .await
    .is_err());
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
        Err(ApiError::TooManyRequests)
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn settings_never_return_the_password_and_keep_it_when_blank(pool: PgPool) {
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
    save(|i| i.password = Some(String::new())).await.unwrap();
    assert_eq!(stored(pool.clone()).await.as_deref(), Some("s3cret-pw"));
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
