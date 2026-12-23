//! Document dates (ADR 0038): an expected delivery before the order date is a 422 (it used to trip the table's CHECK and
//! come back as a 500), and orders and receipts can be back-dated, never into the future.
mod common;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_procurement::requisitions::{
    approve as approve_req, convert, create_requisition, submit,
};
use atlas_procurement::requisitions::{
    ConvertInput, PriceInput, RequisitionInput, RequisitionLineInput,
};
use atlas_procurement::*;
use chrono::{Days, NaiveDate, Utc};
use common::*;
use sqlx::PgPool;
use uuid::Uuid;

fn today() -> NaiveDate {
    Utc::now().date_naive()
}
fn days_ago(n: u64) -> NaiveDate {
    today() - Days::new(n)
}
fn msg(e: ApiError) -> String {
    match e {
        ApiError::Validation(m) => m,
        other => panic!("expected a validation error (422), got {other:?}"),
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_past_expected_date_is_a_validation_error_not_a_server_error(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    // Regression: expected_date yesterday on an order dated today violated CHECK (expected_date >= order_date): HTTP 500.
    let mut i = input(&w, vec![line(w.p1, "1", "1")]);
    i.expected_date = Some(days_ago(1));
    let m = msg(create(&mut tx, &actor(&w), i).await.unwrap_err());
    assert!(
        m.contains("expected delivery date cannot be before the order date"),
        "{m}"
    );
    // Today and later are fine, and so is no date.
    for d in [Some(today()), Some(today() + Days::new(30)), None] {
        let mut i = input(&w, vec![line(w.p1, "1", "1")]);
        i.expected_date = d;
        create(&mut tx, &actor(&w), i).await.unwrap();
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn orders_can_be_back_dated_but_not_into_the_future(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let mut i = input(&w, vec![line(w.p1, "1", "1")]);
    i.order_date = Some(days_ago(200));
    i.expected_date = Some(days_ago(180));
    let po = create(&mut tx, &actor(&w), i).await.unwrap();
    assert_eq!(po.header.order_date, days_ago(200));
    assert_eq!(po.header.expected_date, Some(days_ago(180)));

    // The expected date is judged against the order's own date.
    let mut i = input(&w, vec![line(w.p1, "1", "1")]);
    i.order_date = Some(days_ago(10));
    i.expected_date = Some(days_ago(11));
    msg(create(&mut tx, &actor(&w), i).await.unwrap_err());
    let mut i = input(&w, vec![line(w.p1, "1", "1")]);
    i.order_date = Some(today() + Days::new(1));
    assert!(msg(create(&mut tx, &actor(&w), i).await.unwrap_err()).contains("future"));

    // An edit keeps the stored order date unless it names another, and the expected date is judged against it.
    let mut e = input(&w, vec![line(w.p1, "2", "1")]);
    e.expected_date = Some(days_ago(190));
    let edited = update_draft(&mut tx, &actor(&w), po.header.id, e)
        .await
        .unwrap();
    assert_eq!(edited.header.order_date, days_ago(200));
    let mut e = input(&w, vec![line(w.p1, "2", "1")]);
    e.expected_date = Some(days_ago(201));
    msg(update_draft(&mut tx, &actor(&w), po.header.id, e)
        .await
        .unwrap_err());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_requisition_needed_by_a_past_day_still_converts(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = create_requisition(
        &mut tx,
        &actor(&w),
        RequisitionInput {
            warehouse_id: w.warehouse,
            needed_by: Some(today() + Days::new(5)),
            reason: None,
            estimated_amount: None,
            lines: vec![RequisitionLineInput {
                product_id: w.p1,
                quantity: d("5"),
                notes: None,
            }],
        },
    )
    .await
    .unwrap();
    // The day passes before anybody converts it (a requisition cannot change once submitted, so age it while it is a draft).
    sqlx::query("UPDATE purchase_requisitions SET needed_by = current_date - 3 WHERE id = $1")
        .bind(r.header.id)
        .execute(&mut *tx)
        .await
        .unwrap();
    submit(&mut tx, &actor(&w), r.header.id).await.unwrap();
    approve_req(&mut tx, &approver(&w), r.header.id)
        .await
        .unwrap();
    let full = atlas_procurement::requisitions::get(&mut tx, r.header.id)
        .await
        .unwrap();
    let prices = |full: &atlas_procurement::requisitions::Requisition| {
        full.lines
            .iter()
            .map(|l| PriceInput {
                requisition_line_id: l.id,
                unit_price: d("10"),
                tax_rate: None,
                extensions: None,
            })
            .collect::<Vec<_>>()
    };
    let conv = |expected_date, prices| ConvertInput {
        supplier_id: w.supplier,
        currency: None,
        expected_date,
        notes: None,
        extensions: None,
        prices,
    };
    // An explicit past date is the caller's mistake (422); the stale default is simply dropped.
    msg(convert(
        &mut tx,
        &actor(&w),
        r.header.id,
        conv(Some(days_ago(1)), prices(&full)),
    )
    .await
    .unwrap_err());
    let po = convert(&mut tx, &actor(&w), r.header.id, conv(None, prices(&full)))
        .await
        .unwrap();
    assert_eq!(po.header.expected_date, None);
}

async fn approved(pool: &PgPool, w: &W, order_date: Option<NaiveDate>) -> (Uuid, Uuid) {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let mut i = input(w, vec![line(w.p1, "10", "2")]);
    i.order_date = order_date;
    let po = create(&mut tx, &actor(w), i).await.unwrap();
    approve(&mut tx, &approver(w), po.header.id).await.unwrap();
    tx.commit().await.unwrap();
    (po.header.id, po.lines[0].id)
}

fn rin(line: Uuid, qty: &str, on: Option<NaiveDate>) -> ReceiptInput {
    ReceiptInput {
        received_on: on,
        notes: None,
        lines: vec![ReceiptLineInput {
            purchase_order_line_id: line,
            quantity: d(qty),
        }],
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_receipt_dates_its_stock_movements(pool: PgPool) {
    let w = world(&pool, "A").await;
    let (po, l) = approved(&pool, &w, Some(days_ago(60))).await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    // before the order, or tomorrow: refused, nothing written
    assert!(msg(receive(
        &mut tx,
        &actor(&w),
        po,
        "k0",
        rin(l, "1", Some(days_ago(61)))
    )
    .await
    .unwrap_err())
    .contains("before the order date"));
    assert!(msg(receive(
        &mut tx,
        &actor(&w),
        po,
        "k1",
        rin(l, "1", Some(today() + Days::new(1)))
    )
    .await
    .unwrap_err())
    .contains("future"));
    tx.rollback().await.unwrap();

    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let Received::Created(r) = receive(
        &mut tx,
        &actor(&w),
        po,
        "k2",
        rin(l, "4", Some(days_ago(40))),
    )
    .await
    .unwrap() else {
        panic!("created")
    };
    let on: NaiveDate = sqlx::query_scalar(
        "SELECT (created_at AT TIME ZONE 'UTC')::date FROM stock_movements WHERE source_id = $1",
    )
    .bind(r.header.id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(on, days_ago(40));
    // Without a date the receipt is stamped by the clock, as before.
    let Received::Created(r2) = receive(&mut tx, &actor(&w), po, "k3", rin(l, "1", None))
        .await
        .unwrap()
    else {
        panic!("created")
    };
    let on: NaiveDate = sqlx::query_scalar(
        "SELECT (created_at AT TIME ZONE 'UTC')::date FROM stock_movements WHERE source_id = $1",
    )
    .bind(r2.header.id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(on, today());
    tx.commit().await.unwrap();
}
