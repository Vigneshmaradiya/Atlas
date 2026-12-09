mod common;
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_inventory::counts::*;
use atlas_inventory::{post, Posting};
use common::*;
use rust_decimal::Decimal;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

fn act(id: Uuid) -> Actor<'static> {
    Actor {
        user_id: id,
        request_id: "t",
    }
}

async fn stock(pool: &PgPool, w: &W, product: Uuid, qty: &str) {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    post(
        &mut tx,
        &Posting {
            product_id: product,
            warehouse_id: w.warehouse,
            quantity: d(qty),
            movement_type: "receipt",
            source_type: "test",
            source_id: Uuid::new_v4(),
            created_by: w.user,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn qty(c: &mut PgConnection, w: &W, product: Uuid) -> Decimal {
    sqlx::query_scalar("SELECT COALESCE((SELECT quantity FROM stock_balances WHERE product_id = $1 AND warehouse_id = $2), 0)")
        .bind(product)
        .bind(w.warehouse)
        .fetch_one(c)
        .await
        .unwrap()
}

fn open_all(w: &W) -> OpenCount {
    OpenCount {
        warehouse_id: w.warehouse,
        reason: Some(" cycle count ".into()),
        product_ids: None,
    }
}

/// Counted quantities by product, in the order of `products` (lines themselves come back ordered by product id).
fn counted(c: &Count, products: &[Uuid], q: &[&str]) -> CountUpdate {
    CountUpdate {
        counts: products
            .iter()
            .zip(q)
            .map(|(p, q)| CountedLine {
                line_id: c.lines.iter().find(|l| l.product_id == *p).unwrap().id,
                counted_quantity: Some(d(q)),
            })
            .collect(),
        remove: vec![],
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_count_snapshots_stock_and_posts_the_variances_as_adjustments(pool: PgPool) {
    let w = world(&pool, "A").await;
    stock(&pool, &w, w.p1, "10").await;
    stock(&pool, &w, w.p2, "5").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let c = open(&mut tx, &act(w.user), open_all(&w)).await.unwrap();
    assert_eq!(
        (
            c.header.number.as_str(),
            c.header.status.as_str(),
            c.header.reason.as_deref()
        ),
        ("SC-000001", "open", Some("cycle count"))
    );
    assert_eq!(c.lines.len(), 2);
    // Stock moves after the count opened: the variance is a delta on top of it, not an overwrite.
    post(
        &mut tx,
        &Posting {
            product_id: w.p1,
            warehouse_id: w.warehouse,
            quantity: d("3"),
            movement_type: "receipt",
            source_type: "test",
            source_id: Uuid::new_v4(),
            created_by: w.user,
        },
    )
    .await
    .unwrap();
    // Cannot post before everything is counted.
    assert!(
        matches!(post_count(&mut tx, &act(w.approver), c.header.id).await, Err(ApiError::Conflict(m)) if m.contains("not been counted"))
    );
    let c = update(
        &mut tx,
        &act(w.user),
        c.header.id,
        counted(&c, &[w.p1, w.p2], &["8", "5"]),
    )
    .await
    .unwrap();
    // The person who opened it cannot post it.
    assert!(
        matches!(post_count(&mut tx, &act(w.user), c.header.id).await, Err(ApiError::Conflict(m)) if m.contains("segregation"))
    );
    let p = post_count(&mut tx, &act(w.approver), c.header.id)
        .await
        .unwrap();
    assert_eq!(p.header.status, "posted");
    let first = w.p1;
    // Expected 10, counted 8: minus 2 on top of the 13 now there.
    assert_eq!(qty(&mut tx, &w, first).await, d("11"));
    let moves: i64 = sqlx::query_scalar("SELECT count(*) FROM stock_movements WHERE source_type = 'stock_count' AND source_id = $1 AND movement_type = 'adjustment'")
        .bind(p.header.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(moves, 1, "only the line with a variance posts a movement");
    // Final.
    assert!(matches!(
        post_count(&mut tx, &act(w.approver), p.header.id).await,
        Err(ApiError::Conflict(_))
    ));
    assert!(matches!(
        cancel(&mut tx, &act(w.user), p.header.id).await,
        Err(ApiError::Conflict(_))
    ));
    assert!(matches!(
        update(
            &mut tx,
            &act(w.user),
            p.header.id,
            CountUpdate {
                counts: vec![],
                remove: vec![]
            }
        )
        .await,
        Err(ApiError::Conflict(_))
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn found_stock_adds_and_named_products_may_have_none(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    // Nothing in stock and nothing named: refused.
    assert!(matches!(
        open(&mut tx, &act(w.user), open_all(&w)).await,
        Err(ApiError::Validation(_))
    ));
    let c = open(
        &mut tx,
        &act(w.user),
        OpenCount {
            warehouse_id: w.warehouse,
            reason: None,
            product_ids: Some(vec![w.p1, w.p2]),
        },
    )
    .await
    .unwrap();
    assert!(c.lines.iter().all(|l| l.expected_quantity.is_zero()));
    // Remove one line, count the other.
    let keep = c.lines[0].id;
    let c2 = update(
        &mut tx,
        &act(w.user),
        c.header.id,
        CountUpdate {
            counts: vec![CountedLine {
                line_id: keep,
                counted_quantity: Some(d("7.5")),
            }],
            remove: vec![c.lines[1].id],
        },
    )
    .await
    .unwrap();
    assert_eq!(c2.lines.len(), 1);
    post_count(&mut tx, &act(w.approver), c.header.id)
        .await
        .unwrap();
    assert_eq!(qty(&mut tx, &w, c2.lines[0].product_id).await, d("7.5"));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_variance_that_would_go_below_zero_is_refused_whole(pool: PgPool) {
    let w = world(&pool, "A").await;
    stock(&pool, &w, w.p1, "10").await;
    stock(&pool, &w, w.p2, "10").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let c = open(&mut tx, &act(w.user), open_all(&w)).await.unwrap();
    tx.commit().await.unwrap();
    // 9 of the first product leave after the count opened; the count then says 0 (variance -10, only 1 left).
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    post(
        &mut tx,
        &Posting {
            product_id: w.p1,
            warehouse_id: w.warehouse,
            quantity: d("-9"),
            movement_type: "adjustment",
            source_type: "test",
            source_id: Uuid::new_v4(),
            created_by: w.user,
        },
    )
    .await
    .unwrap();
    update(
        &mut tx,
        &act(w.user),
        c.header.id,
        counted(&c, &[w.p1, w.p2], &["0", "12"]),
    )
    .await
    .unwrap();
    let r = post_count(&mut tx, &act(w.approver), c.header.id).await;
    assert!(matches!(r, Err(ApiError::Conflict(_))), "{r:?}");
    tx.rollback().await.unwrap();
    // Nothing of it was kept: still open, the second product untouched.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert_eq!(
        get(&mut tx, c.header.id).await.unwrap().header.status,
        "open"
    );
    assert_eq!(qty(&mut tx, &w, w.p2).await, d("10"));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn input_checks_cancel_the_database_guards_and_privacy(pool: PgPool) {
    let w = world(&pool, "A").await;
    stock(&pool, &w, w.p1, "4").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(matches!(
        open(
            &mut tx,
            &act(w.user),
            OpenCount {
                warehouse_id: Uuid::new_v4(),
                reason: None,
                product_ids: None
            }
        )
        .await,
        Err(ApiError::Validation(_))
    ));
    assert!(matches!(
        open(
            &mut tx,
            &act(w.user),
            OpenCount {
                warehouse_id: w.warehouse,
                reason: None,
                product_ids: Some(vec![w.p1, w.p1])
            }
        )
        .await,
        Err(ApiError::Validation(_))
    ));
    let c = open(&mut tx, &act(w.user), open_all(&w)).await.unwrap();
    let bad = |q: &str| CountUpdate {
        counts: vec![CountedLine {
            line_id: c.lines[0].id,
            counted_quantity: Some(d(q)),
        }],
        remove: vec![],
    };
    for q in ["-1", "1.00001"] {
        assert!(
            matches!(
                update(&mut tx, &act(w.user), c.header.id, bad(q)).await,
                Err(ApiError::Validation(_))
            ),
            "{q}"
        );
    }
    let stranger = CountUpdate {
        counts: vec![CountedLine {
            line_id: Uuid::new_v4(),
            counted_quantity: Some(d("1")),
        }],
        remove: vec![],
    };
    assert!(matches!(
        update(&mut tx, &act(w.user), c.header.id, stranger).await,
        Err(ApiError::Validation(_))
    ));
    let x = cancel(&mut tx, &act(w.user), c.header.id).await.unwrap();
    assert_eq!(x.header.status, "cancelled");
    tx.commit().await.unwrap();
    // The database refuses what the code never does.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(
        sqlx::query("UPDATE stock_counts SET status = 'open' WHERE id = $1")
            .bind(c.header.id)
            .execute(&mut *tx)
            .await
            .is_err()
    );
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(
        sqlx::query("UPDATE stock_count_lines SET counted_quantity = 1 WHERE count_id = $1")
            .bind(c.header.id)
            .execute(&mut *tx)
            .await
            .is_err()
    );
    let other = world(&pool, "B").await;
    let mut tx = begin_tenant(&pool, other.tenant).await.unwrap();
    assert!(matches!(
        get(&mut tx, c.header.id).await,
        Err(ApiError::NotFound(_))
    ));
}
