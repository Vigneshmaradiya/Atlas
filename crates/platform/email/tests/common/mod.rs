//! Shared by the e-mail tests: a loopback SMTP server, a tenant with a purchase order, and the queue and worker steps.
#![allow(dead_code)]
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_email::{list, put_settings, queue, EmailSettingsInput, Extras, SendEmailInput};
use atlas_errors::ApiError;
use atlas_reliability::drain_after;
use sqlx::PgPool;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use uuid::Uuid;

/// A tiny SMTP server on a loopback port: accepts every mail (or refuses recipients with 550) and keeps what it received.
#[derive(Clone, Default)]
pub struct Fake {
    pub mails: Arc<Mutex<Vec<String>>>,
    /// The `AUTH PLAIN` lines received (base64 of `\0user\0password`).
    pub auths: Arc<Mutex<Vec<String>>>,
}

pub async fn fake_smtp(listener: TcpListener, refuse: bool) -> Fake {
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
                        b"250-fake\r\n250-AUTH PLAIN\r\n250 8BITMIME\r\n"
                    } else if up.starts_with("AUTH PLAIN") {
                        keep.auths.lock().unwrap().push(line.trim().to_string());
                        b"235 2.7.0 ok\r\n"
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

pub struct W {
    pub tenant: Uuid,
    pub user: Uuid,
    pub po: Uuid,
}

pub fn act(u: Uuid) -> Actor<'static> {
    Actor {
        user_id: u,
        request_id: "t",
    }
}

/// A tenant with a user and one purchase order (raw inserts as the table owner), e-mail not yet set up.
pub async fn world(pool: &PgPool, name: &str) -> W {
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

pub fn input(host: &str, port: i32, enabled: bool) -> EmailSettingsInput {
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

pub async fn configure(pool: &PgPool, w: &W, port: i32) {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    put_settings(&mut tx, &act(w.user), input("127.0.0.1", port, true))
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

pub fn send_input(w: &W) -> SendEmailInput {
    SendEmailInput {
        doc_type: "purchase_order".into(),
        doc_id: w.po,
        to: vec!["orders@supplier.test".into()],
        cc: vec![],
        subject: "Purchase order PO-000001".into(),
        message: "Hello,\n\nplease confirm.".into(),
        attach_pdf: true,
        statement: None,
    }
}

pub async fn queue_one(pool: &PgPool, w: &W) -> Result<atlas_email::EmailMessage, ApiError> {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let out = queue(&mut tx, &act(w.user), send_input(w), Extras::default()).await?;
    tx.commit().await.unwrap();
    Ok(out)
}

/// One worker pass the way the worker binary does it (no waiting between tries).
pub async fn work(pool: &PgPool) {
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

pub async fn status(pool: &PgPool, w: &W) -> atlas_email::EmailMessage {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    list(&mut tx, Some(("purchase_order", w.po)), 10)
        .await
        .unwrap()
        .remove(0)
}

/// The server secret for tests that seal passwords (the same value everywhere, so parallel tests do not disagree).
pub const KEY: &str = "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f";

pub fn set_key() {
    std::env::set_var("ATLAS_SECRETS_KEY", KEY);
}

/// base64 of `\0user\0password`, what an `AUTH PLAIN` line carries.
pub fn plain_login(user: &str, password: &str) -> String {
    const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let b = format!("\0{user}\0{password}").into_bytes();
    let mut out = String::new();
    for c in b.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}
