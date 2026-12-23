//! The Phase 2 milestone: order -> approve -> receive -> stock, with retries, failures and tenants.
mod common;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_procurement::*;
use common::*;
use sqlx::PgPool;
use uuid::Uuid;

/// An approved order: 100 of p1 and 50 of p2. Returns (order id, [line1 id, line2 id]).
async fn approved_order(pool: &PgPool, w: &W) -> (Uuid, Vec<Uuid>) {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let po = create(
        &mut tx,
        &actor(w),
        input(w, vec![line(w.p1, "100", "2"), line(w.p2, "50", "4")]),
    )
    .await
    .unwrap();
    approve(&mut tx, &approver(w), po.header.id).await.unwrap();
    tx.commit().await.unwrap();
    (po.header.id, po.lines.iter().map(|l| l.id).collect())
}

fn rin(lines: &[(Uuid, &str)]) -> ReceiptInput {
    ReceiptInput {
        received_on: None,
        notes: None,
        lines: lines
            .iter()
            .map(|(id, q)| ReceiptLineInput {
                purchase_order_line_id: *id,
                quantity: d(q),
            })
            .collect(),
    }
}

async fn receive_committed(
    pool: &PgPool,
    w: &W,
    po: Uuid,
    key: &str,
    r: ReceiptInput,
) -> Result<Received, ApiError> {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let out = receive(&mut tx, &actor(w), po, key, r).await?;
    tx.commit().await.unwrap();
    Ok(out)
}

async fn count(pool: &PgPool, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn partial_receipt_then_retry_then_rest(pool: PgPool) {
    let w = world(&pool, "A").await;
    let (po, lines) = approved_order(&pool, &w).await;

    // Receive 60 of line 1: stock +60, order partially received, one movement, one outbox event.
    let Received::Created(r1) = receive_committed(&pool, &w, po, "k1", rin(&[(lines[0], "60")]))
        .await
        .unwrap()
    else {
        panic!("first call must create")
    };
    assert_eq!(
        (r1.header.number.as_str(), r1.lines.len()),
        ("GR-000001", 1)
    );
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let order = get(&mut tx, po).await.unwrap();
    assert_eq!(order.header.status, "partially_received");
    assert_eq!(order.lines[0].received_quantity, d("60"));
    drop(tx);
    assert_eq!(count(&pool, "SELECT quantity::bigint FROM stock_balances WHERE product_id = (SELECT product_id FROM purchase_order_lines ORDER BY line_no LIMIT 1)").await, 60);

    // The very same request again (a client retry): same receipt back, nothing new.
    let Received::Replayed(again) =
        receive_committed(&pool, &w, po, "k1", rin(&[(lines[0], "60")]))
            .await
            .unwrap()
    else {
        panic!("retry must be recognised")
    };
    assert_eq!(again.header.id, r1.header.id);
    assert_eq!(count(&pool, "SELECT count(*) FROM goods_receipts").await, 1);
    assert_eq!(
        count(&pool, "SELECT count(*) FROM stock_movements").await,
        1
    );
    assert_eq!(
        count(&pool, "SELECT quantity::bigint FROM stock_balances LIMIT 1").await,
        60
    );

    // Same key with a different body is refused, not silently replayed.
    let r = receive_committed(&pool, &w, po, "k1", rin(&[(lines[0], "61")])).await;
    assert!(matches!(r, Err(ApiError::Conflict(m)) if m.contains("Idempotency-Key")));

    // The rest: line 1 (40) and line 2 (50) -> the order is fully received.
    receive_committed(
        &pool,
        &w,
        po,
        "k2",
        rin(&[(lines[0], "40"), (lines[1], "50")]),
    )
    .await
    .unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert_eq!(get(&mut tx, po).await.unwrap().header.status, "received");
    assert_eq!(list_receipts(&mut tx, po).await.unwrap().len(), 2);
    drop(tx);

    // Nothing left: one more unit is over-receipt.
    let r = receive_committed(&pool, &w, po, "k3", rin(&[(lines[0], "0.0001")])).await;
    assert!(matches!(r, Err(ApiError::Conflict(_))), "{r:?}");

    // Ledger and projection agree; events and audit exist.
    assert_eq!(
        count(&pool, "SELECT count(*) FROM stock_movements").await,
        3
    );
    assert_eq!(
        count(&pool, "SELECT (SELECT coalesce(sum(quantity),0) FROM stock_movements)::bigint - (SELECT coalesce(sum(quantity),0) FROM stock_balances)::bigint").await,
        0
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM outbox_events WHERE event_type = 'goods_receipt.posted' AND published_at IS NULL").await, 2);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM audit_logs WHERE action = 'goods_receipt.created'"
        )
        .await,
        2
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn over_receipt_and_bad_input_leave_no_partial_state(pool: PgPool) {
    let w = world(&pool, "A").await;
    let (po, lines) = approved_order(&pool, &w).await;

    // Line 1 is fine, line 2 exceeds its 50: the whole receipt fails and NOTHING is written,
    // not the receipt, the movements, the balance, the number, the outbox event or the key.
    let r = receive_committed(
        &pool,
        &w,
        po,
        "bad",
        rin(&[(lines[0], "10"), (lines[1], "50.0001")]),
    )
    .await;
    assert!(matches!(r, Err(ApiError::Conflict(m)) if m.contains("only 50 left")));
    for t in [
        "goods_receipts",
        "goods_receipt_lines",
        "stock_movements",
        "stock_balances",
        "outbox_events",
        "idempotency_keys",
    ] {
        // Approving the order wrote its own event; only receipt events must be absent.
        let only = if t == "outbox_events" {
            " WHERE event_type <> 'purchase_order.approved'"
        } else {
            ""
        };
        assert_eq!(
            count(&pool, &format!("SELECT count(*) FROM {t}{only}")).await,
            0,
            "{t}"
        );
    }
    assert_eq!(
        count(
            &pool,
            "SELECT coalesce(sum(received_quantity),0)::bigint FROM purchase_order_lines"
        )
        .await,
        0
    );
    // ... and the same key is free to be used for a corrected request.
    receive_committed(&pool, &w, po, "bad", rin(&[(lines[0], "10")]))
        .await
        .unwrap();
    // The failed attempt did not consume a receipt number.
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM goods_receipts WHERE number = 'GR-000001'"
        )
        .await,
        1
    );

    for (key, r) in [
        ("e1", rin(&[])),
        ("e2", rin(&[(lines[0], "0")])),
        ("e3", rin(&[(lines[0], "-1")])),
        ("e4", rin(&[(lines[0], "1.00001")])),
        ("e5", rin(&[(lines[0], "1"), (lines[0], "2")])),
        ("e6", rin(&[(Uuid::new_v4(), "1")])),
        ("bad key!", rin(&[(lines[0], "1")])),
    ] {
        let out = receive_committed(&pool, &w, po, key, r).await;
        assert!(
            matches!(out, Err(ApiError::Validation(_))),
            "{key}: {out:?}"
        );
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn only_approved_orders_can_receive(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let draft = create(&mut tx, &actor(&w), input(&w, vec![line(w.p1, "5", "1")]))
        .await
        .unwrap();
    let cancelled = create(&mut tx, &actor(&w), input(&w, vec![line(w.p1, "5", "1")]))
        .await
        .unwrap();
    cancel(&mut tx, &actor(&w), cancelled.header.id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for (key, po) in [("d", &draft), ("c", &cancelled)] {
        let r =
            receive_committed(&pool, &w, po.header.id, key, rin(&[(po.lines[0].id, "1")])).await;
        assert!(matches!(r, Err(ApiError::Conflict(_))), "{r:?}");
    }
    // An approved order that got goods can no longer be cancelled.
    let (po, lines) = approved_order(&pool, &w).await;
    receive_committed(&pool, &w, po, "ok", rin(&[(lines[0], "1")]))
        .await
        .unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(matches!(
        cancel(&mut tx, &actor(&w), po).await,
        Err(ApiError::Conflict(_))
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn concurrent_duplicate_requests_create_stock_once(pool: PgPool) {
    let w = world(&pool, "A").await;
    let (po, lines) = approved_order(&pool, &w).await;
    let attempts =
        (0..6).map(|_| receive_committed(&pool, &w, po, "same-key", rin(&[(lines[0], "60")])));
    let results = futures_util::future::join_all(attempts).await;
    let created = results
        .iter()
        .filter(|r| matches!(r, Ok(Received::Created(_))))
        .count();
    let replayed = results
        .iter()
        .filter(|r| matches!(r, Ok(Received::Replayed(_))))
        .count();
    assert_eq!(
        (created, replayed),
        (1, 5),
        "{:?}",
        results.iter().map(|r| r.is_ok()).collect::<Vec<_>>()
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM goods_receipts").await, 1);
    assert_eq!(
        count(&pool, "SELECT quantity::bigint FROM stock_balances").await,
        60
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM stock_movements").await,
        1
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn concurrent_different_receipts_cannot_over_receive(pool: PgPool) {
    let w = world(&pool, "A").await;
    let (po, lines) = approved_order(&pool, &w).await;
    let line0 = lines[0];
    // Ten distinct requests of 20 against 100 ordered: exactly five can succeed.
    let attempts = (0..10).map(|i| {
        let key = format!("k{i}");
        let (pool, w) = (&pool, &w);
        async move { receive_committed(pool, w, po, &key, rin(&[(line0, "20")])).await }
    });
    let results = futures_util::future::join_all(attempts).await;
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 5);
    assert_eq!(
        count(&pool, "SELECT quantity::bigint FROM stock_balances").await,
        100
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn ledger_is_immutable_and_tenants_are_isolated(pool: PgPool) {
    let (a, b) = (world(&pool, "A").await, world(&pool, "B").await);
    let (po, lines) = approved_order(&pool, &a).await;
    receive_committed(&pool, &a, po, "k", rin(&[(lines[0], "5")]))
        .await
        .unwrap();

    for sql in [
        "UPDATE stock_movements SET quantity = 999",
        "DELETE FROM stock_movements",
        "UPDATE goods_receipts SET notes = 'x'",
        "DELETE FROM goods_receipt_lines",
    ] {
        assert!(sqlx::query(sql).execute(&pool).await.is_err(), "{sql}");
    }

    // Tenant B sees nothing and cannot receive against A's order, even by guessing ids and keys.
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert!(atlas_inventory::list_balances(&mut tx, &Default::default())
        .await
        .unwrap()
        .items
        .is_empty());
    assert_eq!(
        atlas_inventory::list_movements(&mut tx, &Default::default())
            .await
            .unwrap()
            .total,
        0
    );
    assert!(matches!(
        list_receipts(&mut tx, po).await,
        Err(ApiError::NotFound(_))
    ));
    let r = receive(&mut tx, &actor(&b), po, "k", rin(&[(lines[0], "5")])).await;
    assert!(matches!(r, Err(ApiError::NotFound(_))), "{:?}", r.is_ok());
    drop(tx);

    // A's view shows the stock and the movement that explains it.
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    let bal = atlas_inventory::list_balances(&mut tx, &Default::default())
        .await
        .unwrap()
        .items;
    assert_eq!((bal.len(), bal[0].quantity), (1, d("5")));
    // Search, paging and sort are validated; a miss is an empty page, not an error.
    let search = |q: &str, limit: Option<i64>| atlas_inventory::BalanceListParams {
        q: Some(q.into()),
        limit,
        ..Default::default()
    };
    let hit = atlas_inventory::list_balances(&mut tx, &search(&bal[0].sku, None))
        .await
        .unwrap();
    assert_eq!(hit.total, 1);
    let miss = atlas_inventory::list_balances(&mut tx, &search("no such stock", None))
        .await
        .unwrap();
    assert_eq!(miss.total, 0);
    assert!(
        atlas_inventory::list_balances(&mut tx, &search("x", Some(0)))
            .await
            .is_err()
    );
    let bad = atlas_inventory::BalanceListParams {
        sort: Some("quantity; DROP TABLE stock_balances".into()),
        ..Default::default()
    };
    assert!(atlas_inventory::list_balances(&mut tx, &bad).await.is_err());
    let mv = atlas_inventory::list_movements(&mut tx, &Default::default())
        .await
        .unwrap();
    assert_eq!(
        (
            mv.total,
            mv.items[0].quantity,
            mv.items[0].movement_type.as_str()
        ),
        (1, d("5"), "receipt")
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn stock_cannot_go_negative(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = atlas_inventory::post(
        &mut tx,
        &atlas_inventory::Posting {
            product_id: w.p1,
            warehouse_id: w.warehouse,
            quantity: d("-1"),
            movement_type: "adjustment",
            source_type: "test",
            source_id: Uuid::new_v4(),
            created_by: w.user,
        },
    )
    .await;
    assert!(matches!(r, Err(ApiError::Conflict(m)) if m.contains("not enough stock")));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn stock_can_leave_down_to_exactly_zero_and_no_further(pool: PgPool) {
    let w = world(&pool, "A").await;
    let post = |qty: &'static str| {
        let (pool, w) = (pool.clone(), &w);
        async move {
            let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
            let r = atlas_inventory::post(
                &mut tx,
                &atlas_inventory::Posting {
                    product_id: w.p1,
                    warehouse_id: w.warehouse,
                    quantity: d(qty),
                    movement_type: "adjustment",
                    source_type: "test",
                    source_id: Uuid::new_v4(),
                    created_by: w.user,
                },
            )
            .await;
            if r.is_ok() {
                tx.commit().await.unwrap();
            }
            r.map(|_| ())
        }
    };
    post("10").await.unwrap();
    post("-4").await.unwrap(); // partly out
    assert!(matches!(post("-6.0001").await, Err(ApiError::Conflict(_)))); // more than there is
    post("-6").await.unwrap(); // exactly the rest
    assert!(matches!(post("-0.0001").await, Err(ApiError::Conflict(_)))); // nothing left
    assert_eq!(
        count(&pool, "SELECT quantity::bigint FROM stock_balances").await,
        0
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM stock_movements").await,
        3
    ); // refused postings left no row
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn expired_idempotency_keys_are_forgotten_and_purged(pool: PgPool) {
    let w = world(&pool, "A").await;
    let req = serde_json::json!({ "x": 1 });
    let claim = |key: &'static str| {
        let (pool, w, req) = (pool.clone(), &w, &req);
        async move {
            let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
            let c = atlas_reliability::claim(&mut tx, "t", key, req)
                .await
                .unwrap();
            if let atlas_reliability::Claim::New = c {
                atlas_reliability::complete(&mut tx, "t", key, Uuid::new_v4())
                    .await
                    .unwrap();
            }
            tx.commit().await.unwrap();
            c
        }
    };
    assert_eq!(claim("k").await, atlas_reliability::Claim::New);
    assert!(matches!(
        claim("k").await,
        atlas_reliability::Claim::Replay(_)
    ));
    // Past its window the key is forgotten: the same key claims again, and old rows can be purged.
    sqlx::query("UPDATE idempotency_keys SET expires_at = now() - interval '1 second'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(claim("k").await, atlas_reliability::Claim::New);
    claim("other").await;
    sqlx::query(
        "UPDATE idempotency_keys SET expires_at = now() - interval '1 second' WHERE key = 'other'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert_eq!(atlas_reliability::purge_expired(&mut tx).await.unwrap(), 1);
    tx.commit().await.unwrap();
    assert_eq!(
        count(&pool, "SELECT count(*) FROM idempotency_keys").await,
        1
    );
}
