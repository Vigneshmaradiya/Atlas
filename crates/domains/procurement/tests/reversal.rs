//! Reversing a goods receipt: stock goes back by counter-movements, history is never edited.
mod common;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_procurement::*;
use common::*;
use sqlx::PgPool;
use uuid::Uuid;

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

async fn receive_ok(pool: &PgPool, w: &W, po: Uuid, key: &str, lines: &[(Uuid, &str)]) -> Uuid {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let r = ReceiptInput {
        received_on: None,
        notes: None,
        lines: lines
            .iter()
            .map(|(id, q)| ReceiptLineInput {
                purchase_order_line_id: *id,
                quantity: d(q),
            })
            .collect(),
    };
    let Received::Created(g) = receive(&mut tx, &actor(w), po, key, r).await.unwrap() else {
        panic!("expected a new receipt")
    };
    tx.commit().await.unwrap();
    g.header.id
}

async fn reverse_committed(
    pool: &PgPool,
    w: &W,
    receipt: Uuid,
    key: &str,
    reason: &str,
) -> Result<Received, ApiError> {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let out = reverse(&mut tx, &actor(w), receipt, key, reason).await?;
    tx.commit().await.unwrap();
    Ok(out)
}

async fn n(pool: &PgPool, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

async fn status(pool: &PgPool, w: &W, po: Uuid) -> String {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    get(&mut tx, po).await.unwrap().header.status
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn reversal_returns_stock_and_order_state_and_keeps_history(pool: PgPool) {
    let w = world(&pool, "A").await;
    let (po, lines) = approved_order(&pool, &w).await;
    let r1 = receive_ok(&pool, &w, po, "r1", &[(lines[0], "60")]).await;
    let r2 = receive_ok(&pool, &w, po, "r2", &[(lines[0], "40"), (lines[1], "50")]).await;
    assert_eq!(status(&pool, &w, po).await, "received");

    // Reverse the second delivery: back to partially received, stock 60 of p1 and 0 of p2.
    let Received::Created(rev) = reverse_committed(&pool, &w, r2, "x1", " wrong truck ")
        .await
        .unwrap()
    else {
        panic!("first reversal must be new")
    };
    assert_eq!(rev.header.reversal_reason.as_deref(), Some("wrong truck"));
    assert!(rev.header.reversed_at.is_some());
    assert_eq!(status(&pool, &w, po).await, "partially_received");
    assert_eq!(
        n(
            &pool,
            "SELECT coalesce(sum(quantity),0)::bigint FROM stock_balances"
        )
        .await,
        60
    );
    // History is intact: original +100/+50 rows stay, counter-movements were appended.
    assert_eq!(
        n(
            &pool,
            "SELECT count(*) FROM stock_movements WHERE movement_type = 'receipt'"
        )
        .await,
        3
    );
    assert_eq!(n(&pool, "SELECT count(*) FROM stock_movements WHERE movement_type = 'reversal' AND quantity < 0").await, 2);
    // Ledger = projection.
    assert_eq!(
        n(&pool, "SELECT (SELECT sum(quantity) FROM stock_movements)::bigint - (SELECT sum(quantity) FROM stock_balances)::bigint").await,
        0
    );
    assert_eq!(
        n(
            &pool,
            "SELECT count(*) FROM audit_logs WHERE action = 'goods_receipt.reversed'"
        )
        .await,
        1
    );
    assert_eq!(
        n(
            &pool,
            "SELECT count(*) FROM outbox_events WHERE event_type = 'goods_receipt.reversed'"
        )
        .await,
        1
    );

    // Reverse the first too: everything is back to an approved order with no stock.
    reverse_committed(&pool, &w, r1, "x2", "cancelled delivery")
        .await
        .unwrap();
    assert_eq!(status(&pool, &w, po).await, "approved");
    assert_eq!(
        n(
            &pool,
            "SELECT coalesce(sum(quantity),0)::bigint FROM stock_balances"
        )
        .await,
        0
    );
    assert_eq!(
        n(
            &pool,
            "SELECT coalesce(sum(received_quantity),0)::bigint FROM purchase_order_lines"
        )
        .await,
        0
    );

    // The goods can be received again afterwards (a corrected delivery).
    receive_ok(&pool, &w, po, "again", &[(lines[0], "100")]).await;
    assert_eq!(status(&pool, &w, po).await, "partially_received");

    // The reversal and the movements are history: they cannot be changed.
    for sql in [
        "UPDATE goods_receipt_reversals SET reason = 'x'",
        "DELETE FROM goods_receipt_reversals",
    ] {
        assert!(sqlx::query(sql).execute(&pool).await.is_err(), "{sql}");
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_receipt_is_reversed_once_and_retries_are_safe(pool: PgPool) {
    let w = world(&pool, "A").await;
    let (po, lines) = approved_order(&pool, &w).await;
    let r = receive_ok(&pool, &w, po, "r", &[(lines[0], "10")]).await;

    reverse_committed(&pool, &w, r, "k", "oops").await.unwrap();
    // Same key, same reason: the original result, nothing new.
    let again = reverse_committed(&pool, &w, r, "k", "oops").await.unwrap();
    assert!(matches!(again, Received::Replayed(_)));
    // Same key, different reason: refused. New key: it is already reversed.
    assert!(
        matches!(reverse_committed(&pool, &w, r, "k", "other").await, Err(ApiError::Conflict(m)) if m.contains("Idempotency-Key"))
    );
    assert!(
        matches!(reverse_committed(&pool, &w, r, "k2", "oops").await, Err(ApiError::Conflict(m)) if m.contains("already reversed"))
    );
    assert_eq!(
        n(
            &pool,
            "SELECT count(*) FROM stock_movements WHERE movement_type = 'reversal'"
        )
        .await,
        1
    );
    assert_eq!(
        n(&pool, "SELECT count(*) FROM goods_receipt_reversals").await,
        1
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn cannot_reverse_stock_that_already_left(pool: PgPool) {
    let w = world(&pool, "A").await;
    let (po, lines) = approved_order(&pool, &w).await;
    let r = receive_ok(&pool, &w, po, "r", &[(lines[0], "60")]).await;

    // 30 of the 60 were issued out (an adjustment).
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    atlas_inventory::post(
        &mut tx,
        &atlas_inventory::Posting {
            product_id: w.p1,
            warehouse_id: w.warehouse,
            quantity: d("-30"),
            movement_type: "adjustment",
            source_type: "test",
            source_id: Uuid::new_v4(),
            created_by: w.user,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let out = reverse_committed(&pool, &w, r, "k", "return").await;
    assert!(matches!(out, Err(ApiError::Conflict(m)) if m.contains("already left")));
    // All or nothing: no reversal, order state and stock untouched, key not consumed.
    assert_eq!(
        n(&pool, "SELECT count(*) FROM goods_receipt_reversals").await,
        0
    );
    assert_eq!(
        n(
            &pool,
            "SELECT count(*) FROM idempotency_keys WHERE scope LIKE 'goods_receipt_reversal%'"
        )
        .await,
        0
    );
    assert_eq!(
        n(&pool, "SELECT quantity::bigint FROM stock_balances").await,
        30
    );
    assert_eq!(
        n(
            &pool,
            "SELECT received_quantity::bigint FROM purchase_order_lines ORDER BY line_no LIMIT 1"
        )
        .await,
        60
    );
    assert_eq!(status(&pool, &w, po).await, "partially_received");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn validation_and_tenant_isolation(pool: PgPool) {
    let (a, b) = (world(&pool, "A").await, world(&pool, "B").await);
    let (po, lines) = approved_order(&pool, &a).await;
    let r = receive_ok(&pool, &a, po, "r", &[(lines[0], "5")]).await;

    for (key, reason) in [("k", ""), ("k", "   "), ("bad key!", "why"), ("", "why")] {
        assert!(
            matches!(
                reverse_committed(&pool, &a, r, key, reason).await,
                Err(ApiError::Validation(_))
            ),
            "{key:?} {reason:?}"
        );
    }
    let long = "x".repeat(501);
    assert!(matches!(
        reverse_committed(&pool, &a, r, "k", &long).await,
        Err(ApiError::Validation(_))
    ));

    // Another tenant cannot see or reverse it.
    assert!(matches!(
        reverse_committed(&pool, &b, r, "k", "why").await,
        Err(ApiError::NotFound(_))
    ));
    assert_eq!(
        n(&pool, "SELECT count(*) FROM goods_receipt_reversals").await,
        0
    );
    // And a nonexistent id is a plain 404.
    assert!(matches!(
        reverse_committed(&pool, &a, Uuid::new_v4(), "k9", "why").await,
        Err(ApiError::NotFound(_))
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn order_cannot_be_cancelled_after_all_receipts_are_reversed_is_allowed(pool: PgPool) {
    // Once every receipt is reversed nothing is received, so the order may be cancelled again.
    let w = world(&pool, "A").await;
    let (po, lines) = approved_order(&pool, &w).await;
    let r = receive_ok(&pool, &w, po, "r", &[(lines[0], "5")]).await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(matches!(
        cancel(&mut tx, &actor(&w), po).await,
        Err(ApiError::Conflict(_))
    ));
    drop(tx);
    reverse_committed(&pool, &w, r, "k", "return to supplier")
        .await
        .unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert_eq!(
        cancel(&mut tx, &actor(&w), po).await.unwrap().header.status,
        "cancelled"
    );
}
