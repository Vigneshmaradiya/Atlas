use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_reliability::Event;
use atlas_webhooks::*;
use serde_json::json;
use sqlx::PgPool;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

const LOCAL: Local = Local(true);

async fn tenant(pool: &PgPool, name: &str) -> (Uuid, Uuid) {
    let t: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap();
    let u: Uuid = sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', $2) RETURNING id",
    )
    .bind(t)
    .bind(name)
    .fetch_one(pool)
    .await
    .unwrap();
    (t, u)
}

type Seen = Arc<Mutex<Vec<(String, String)>>>;

/// A receiver on a free local port that answers every request with `status` and remembers (headers, body).
async fn receiver(status: u16) -> (String, Seen) {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/hook", l.local_addr().unwrap());
    let seen: Seen = Arc::default();
    let log = seen.clone();
    tokio::spawn(async move {
        loop {
            let (mut s, _) = l.accept().await.unwrap();
            let log = log.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let (head_end, len) = loop {
                    let n = s.read(&mut chunk).await.unwrap();
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..i]).to_lowercase();
                        let len = head
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length: "))
                            .and_then(|v| v.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        break (i + 4, len);
                    }
                    if n == 0 {
                        return;
                    }
                };
                while buf.len() < head_end + len {
                    let n = s.read(&mut chunk).await.unwrap();
                    buf.extend_from_slice(&chunk[..n]);
                }
                log.lock().unwrap().push((
                    String::from_utf8_lossy(&buf[..head_end]).to_string(),
                    String::from_utf8_lossy(&buf[head_end..]).to_string(),
                ));
                let _ = s.write_all(format!("HTTP/1.1 {status} X\r\ncontent-length: 2\r\nconnection: close\r\n\r\nno").as_bytes()).await;
            });
        }
    });
    (url, seen)
}

fn event(kind: &str) -> Event {
    Event {
        id: Uuid::new_v4(),
        tenant_id: Uuid::nil(),
        event_type: kind.into(),
        aggregate_type: "goods_receipt".into(),
        aggregate_id: Uuid::new_v4(),
        schema_version: 1,
        payload: json!({ "number": "GR-1" }),
    }
}

async fn endpoint(pool: &PgPool, t: Uuid, u: Uuid, url: &str, events: &[&str]) -> WithSecret {
    let mut tx = begin_tenant(pool, t).await.unwrap();
    let r = create_endpoint(
        &mut tx,
        &Actor {
            user_id: u,
            request_id: "t",
        },
        NewEndpoint {
            url: url.into(),
            description: None,
            event_types: events.iter().map(|s| s.to_string()).collect(),
        },
        LOCAL,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    r
}

async fn fan(pool: &PgPool, t: Uuid, e: &Event) {
    let mut tx = begin_tenant(pool, t).await.unwrap();
    fan_out(&mut tx, e).await.unwrap();
    tx.commit().await.unwrap();
}

async fn deliveries(pool: &PgPool, t: Uuid, ep: Uuid) -> Vec<Delivery> {
    let mut tx = begin_tenant(pool, t).await.unwrap();
    list_deliveries(&mut tx, ep).await.unwrap()
}

async fn make_due(pool: &PgPool) {
    sqlx::query("UPDATE webhook_deliveries SET next_attempt_at = now() - interval '1 second' WHERE status = 'pending'").execute(pool).await.unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn endpoints_are_validated_and_the_secret_is_shown_once(pool: PgPool) {
    let (t, u) = tenant(&pool, "A").await;
    let actor = Actor {
        user_id: u,
        request_id: "t",
    };
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    let new = |url: &str, ev: &[&str]| NewEndpoint {
        url: url.into(),
        description: None,
        event_types: ev.iter().map(|s| s.to_string()).collect(),
    };
    for (name, input, local) in [
        (
            "http outside development",
            new("http://example.com/h", &["goods_receipt.posted"]),
            Local(false),
        ),
        ("not a url", new("nope", &["goods_receipt.posted"]), LOCAL),
        (
            "credentials in the url",
            new("https://a:b@example.com/h", &["goods_receipt.posted"]),
            LOCAL,
        ),
        (
            "internal event",
            new("https://example.com/h", &["stock.moved"]),
            LOCAL,
        ),
        ("no events", new("https://example.com/h", &[]), LOCAL),
    ] {
        let r = create_endpoint(&mut tx, &actor, input, local).await;
        assert!(matches!(r, Err(ApiError::Validation(_))), "{name}: {r:?}");
        tx.rollback().await.unwrap();
        tx = begin_tenant(&pool, t).await.unwrap();
    }
    let made = create_endpoint(
        &mut tx,
        &actor,
        new(
            "https://example.com/h",
            &["goods_receipt.posted", "goods_receipt.posted"],
        ),
        Local(false),
    )
    .await
    .unwrap();
    assert!(made.secret.as_deref().unwrap().starts_with("whsec_"));
    assert_eq!(made.endpoint.event_types, vec!["goods_receipt.posted"]);
    let id = made.endpoint.id;
    let rotated = update_endpoint(
        &mut tx,
        &actor,
        id,
        EndpointPatch {
            url: None,
            description: None,
            event_types: None,
            active: None,
            rotate_secret: Some(true),
        },
        LOCAL,
    )
    .await
    .unwrap();
    assert_ne!(rotated.secret, made.secret);
    let plain = update_endpoint(
        &mut tx,
        &actor,
        id,
        EndpointPatch {
            url: None,
            description: Some("ops".into()),
            event_types: None,
            active: None,
            rotate_secret: None,
        },
        LOCAL,
    )
    .await
    .unwrap();
    assert!(plain.secret.is_none());
    // The secret is in the table for the worker but in no audit entry.
    let leaked: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM audit_logs WHERE metadata::text LIKE '%whsec_%')",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert!(!leaked);
    tx.commit().await.unwrap();

    // Another tenant sees none of it.
    let (t2, _) = tenant(&pool, "B").await;
    let mut tx = begin_tenant(&pool, t2).await.unwrap();
    assert!(list_endpoints(&mut tx).await.unwrap().is_empty());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn only_public_events_fan_out_once_to_matching_endpoints(pool: PgPool) {
    let (t, u) = tenant(&pool, "A").await;
    let wants = endpoint(
        &pool,
        t,
        u,
        "https://example.com/a",
        &["goods_receipt.posted"],
    )
    .await
    .endpoint;
    let other = endpoint(
        &pool,
        t,
        u,
        "https://example.com/b",
        &["purchase_order.approved"],
    )
    .await
    .endpoint;
    fan(&pool, t, &event("stock.moved")).await;
    let e = event("goods_receipt.posted");
    fan(&pool, t, &e).await;
    fan(&pool, t, &e).await; // the outbox is at-least-once
    let d = deliveries(&pool, t, wants.id).await;
    assert_eq!(d.len(), 1);
    assert!(deliveries(&pool, t, other.id).await.is_empty());
    let body: serde_json::Value = sqlx::query_scalar("SELECT payload FROM webhook_deliveries")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(body["type"], "goods_receipt.posted");
    assert_eq!(body["data"]["number"], "GR-1");
    assert_eq!(body["data"]["goods_receipt_id"], json!(e.aggregate_id));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_delivery_is_signed_sent_and_retried_on_its_own_clock(pool: PgPool) {
    let (t, u) = tenant(&pool, "A").await;
    let (url, seen) = receiver(200).await;
    let made = endpoint(&pool, t, u, &url, &["goods_receipt.posted"]).await;
    let secret = made.secret.unwrap();
    let ep = made.endpoint.id;
    let e = event("goods_receipt.posted");
    fan(&pool, t, &e).await;
    assert_eq!(send_due(&pool, LOCAL).await.unwrap(), 1);
    let d = &deliveries(&pool, t, ep).await[0];
    assert_eq!(
        (d.status.as_str(), d.attempts, d.response_status),
        ("succeeded", 1, Some(200))
    );
    let (head, body) = seen.lock().unwrap()[0].clone();
    let head = head.to_lowercase();
    assert!(
        head.contains(&format!("atlas-event-id: {}", e.id))
            && head.contains("atlas-event-type: goods_receipt.posted")
    );
    // The receiver can verify: recompute the signature from the timestamp in the header, the secret and the exact body.
    let sig = head
        .lines()
        .find_map(|l| l.strip_prefix("atlas-signature: "))
        .unwrap()
        .trim()
        .to_string();
    let ts: i64 = sig
        .strip_prefix("t=")
        .unwrap()
        .split(',')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(sig, signature(&secret, ts, &body).to_lowercase());
    // Nothing more is due.
    assert_eq!(send_due(&pool, LOCAL).await.unwrap(), 0);

    // A failing receiver: stays pending with a later attempt time, fails for good after six attempts, and can be sent again.
    let (bad, _) = receiver(500).await;
    let ep2 = endpoint(&pool, t, u, &bad, &["purchase_order.approved"])
        .await
        .endpoint
        .id;
    let mut po = event("purchase_order.approved");
    po.aggregate_type = "purchase_order".into();
    fan(&pool, t, &po).await;
    send_due(&pool, LOCAL).await.unwrap();
    let d = &deliveries(&pool, t, ep2).await[0];
    assert_eq!(
        (d.status.as_str(), d.attempts, d.response_status),
        ("pending", 1, Some(500))
    );
    assert!(
        d.last_error.as_deref().unwrap().contains("500") && d.next_attempt_at > chrono::Utc::now()
    );
    assert_eq!(send_due(&pool, LOCAL).await.unwrap(), 0, "not due yet");
    for _ in 0..5 {
        make_due(&pool).await;
        send_due(&pool, LOCAL).await.unwrap();
    }
    let d = &deliveries(&pool, t, ep2).await[0];
    assert_eq!((d.status.as_str(), d.attempts), ("failed", 6));
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    retry_delivery(
        &mut tx,
        &Actor {
            user_id: u,
            request_id: "t",
        },
        d.id,
    )
    .await
    .unwrap();
    assert!(matches!(
        retry_delivery(
            &mut tx,
            &Actor {
                user_id: u,
                request_id: "t"
            },
            d.id
        )
        .await,
        Err(ApiError::Conflict(_))
    ));
    tx.commit().await.unwrap();
    assert_eq!(deliveries(&pool, t, ep2).await[0].status, "pending");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn internal_addresses_are_refused_and_a_failing_endpoint_is_switched_off(pool: PgPool) {
    let (t, u) = tenant(&pool, "A").await;
    // Allowed to be saved (https), refused when sent: the host resolves to loopback and nothing connects.
    let ep = endpoint(
        &pool,
        t,
        u,
        "https://127.0.0.1:9/h",
        &["goods_receipt.posted"],
    )
    .await
    .endpoint
    .id;
    fan(&pool, t, &event("goods_receipt.posted")).await;
    send_due(&pool, Local(false)).await.unwrap();
    let d = &deliveries(&pool, t, ep).await[0];
    assert_eq!((d.status.as_str(), d.response_status), ("pending", None));
    assert!(
        d.last_error.as_deref().unwrap().contains("non-public"),
        "{:?}",
        d.last_error
    );

    // The 20th failure in a row switches the endpoint off and says so in the audit log.
    sqlx::query("UPDATE webhook_endpoints SET consecutive_failures = 18")
        .execute(&pool)
        .await
        .unwrap();
    make_due(&pool).await;
    send_due(&pool, Local(false)).await.unwrap();
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    assert!(
        list_endpoints(&mut tx).await.unwrap()[0].active,
        "19 failures: still on"
    );
    tx.commit().await.unwrap();
    make_due(&pool).await;
    send_due(&pool, Local(false)).await.unwrap();
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    let e = &list_endpoints(&mut tx).await.unwrap()[0];
    assert!(!e.active && e.consecutive_failures == 20);
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'webhook_endpoint.switched_off'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(n, 1);
    // Switching it back on clears the count.
    let back = update_endpoint(
        &mut tx,
        &Actor {
            user_id: u,
            request_id: "t",
        },
        ep,
        EndpointPatch {
            url: None,
            description: None,
            event_types: None,
            active: Some(true),
            rotate_secret: None,
        },
        LOCAL,
    )
    .await
    .unwrap();
    assert!(back.endpoint.active && back.endpoint.consecutive_failures == 0);
}
