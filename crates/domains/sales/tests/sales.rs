use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_inventory::reservations::{self, ReservationInput};
use atlas_inventory::{post, Posting};
use atlas_master_data::customers::{create as new_customer, NewCustomer};
use atlas_sales::deliveries::{self, DeliveryInput, DeliveryLineInput};
use atlas_sales::orders::{self, ConfirmInput, OrderInput};
use atlas_sales::quotations::{self, QuotationInput};
use atlas_sales::{ListParams, SalesLineInput};
use rust_decimal::Decimal;
use sqlx::PgPool;
use std::str::FromStr;
use uuid::Uuid;

struct W {
    tenant: Uuid,
    user: Uuid,
    warehouse: Uuid,
    p1: Uuid,
    customer: Uuid,
}

fn d(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

fn act(id: Uuid) -> Actor<'static> {
    Actor {
        user_id: id,
        request_id: "t",
    }
}

async fn world(pool: &PgPool, name: &str, credit_limit: Option<&str>) -> W {
    let tenant: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap();
    let user: Uuid = sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', $2) RETURNING id",
    )
    .bind(tenant)
    .bind(name)
    .fetch_one(pool)
    .await
    .unwrap();
    let a = act(user);
    let mut tx = begin_tenant(pool, tenant).await.unwrap();
    let co = atlas_organisation::create_company(
        &mut tx,
        &a,
        atlas_organisation::NewCompany { name: "Co".into() },
    )
    .await
    .unwrap();
    let wh = atlas_organisation::create_warehouse(
        &mut tx,
        &a,
        atlas_organisation::NewWarehouse {
            company_id: co.id,
            code: "MAIN".into(),
            name: "Main".into(),
        },
    )
    .await
    .unwrap();
    let unit = atlas_master_data::create_unit(
        &mut tx,
        &a,
        atlas_master_data::NewUnit {
            code: "KG".into(),
            name: "Kg".into(),
        },
    )
    .await
    .unwrap();
    let p1 = atlas_master_data::create_product(
        &mut tx,
        &a,
        atlas_master_data::NewProduct {
            extensions: None,
            sku: "P1".into(),
            name: "P1".into(),
            unit_id: unit.id,
        },
    )
    .await
    .unwrap();
    let cu = new_customer(
        &mut tx,
        &a,
        NewCustomer {
            code: "c1".into(),
            name: "Customer".into(),
            email: None,
            phone: None,
            payment_terms_days: Some(30),
            credit_limit: credit_limit.map(d),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    W {
        tenant,
        user,
        warehouse: wh.id,
        p1: p1.id,
        customer: cu.id,
    }
}

async fn stock(pool: &PgPool, w: &W, qty: &str) {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    post(
        &mut tx,
        &Posting {
            product_id: w.p1,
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

async fn on_hand(pool: &PgPool, w: &W) -> Decimal {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    sqlx::query_scalar("SELECT COALESCE((SELECT quantity FROM stock_balances WHERE product_id = $1 AND warehouse_id = $2), 0)")
        .bind(w.p1)
        .bind(w.warehouse)
        .fetch_one(&mut *tx)
        .await
        .unwrap()
}

fn order_input(w: &W, qty: &str, price: &str, reserve: bool) -> OrderInput {
    OrderInput {
        order_date: None,
        exchange_rate: None,
        customer_id: w.customer,
        warehouse_id: w.warehouse,
        currency: None,
        delivery_date: None,
        notes: None,
        reserve_stock: Some(reserve),
        lines: vec![SalesLineInput {
            product_id: w.p1,
            quantity: d(qty),
            unit_price: d(price),
            tax_code_id: None,
            tax_group_id: None,
        }],
    }
}

/// A confirmed order (committed), returning its id and its single line's id.
async fn confirmed(pool: &PgPool, w: &W, qty: &str, price: &str, reserve: bool) -> (Uuid, Uuid) {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let o = orders::create(&mut tx, &act(w.user), order_input(w, qty, price, reserve))
        .await
        .unwrap();
    let o = orders::confirm(
        &mut tx,
        &act(w.user),
        o.header.id,
        ConfirmInput {
            override_reason: None,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    (o.header.id, o.lines[0].id)
}

fn deliver(line: Uuid, qty: &str) -> DeliveryInput {
    DeliveryInput {
        delivered_on: None,
        notes: None,
        lines: vec![DeliveryLineInput {
            sales_order_line_id: line,
            quantity: d(qty),
        }],
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn quotation_becomes_an_order_once(pool: PgPool) {
    let w = world(&pool, "A", None).await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let a = act(w.user);
    let q = quotations::create(
        &mut tx,
        &a,
        QuotationInput {
            exchange_rate: Some(d("83.5")),
            customer_id: w.customer,
            warehouse_id: w.warehouse,
            currency: Some("usd".into()),
            valid_until: None,
            notes: None,
            lines: vec![SalesLineInput {
                product_id: w.p1,
                quantity: d("3"),
                unit_price: d("2.5"),
                tax_code_id: None,
                tax_group_id: None,
            }],
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (q.header.number.as_str(), q.header.currency.as_str()),
        ("QT-000001", "USD")
    );
    assert_eq!(q.header.total, d("7.50"));
    // Only a sent quotation can be accepted, and only an accepted one becomes an order.
    assert!(matches!(
        quotations::accept(&mut tx, &a, q.header.id).await,
        Err(ApiError::Conflict(_))
    ));
    assert!(matches!(
        orders::from_quotation(&mut tx, &a, q.header.id).await,
        Err(ApiError::Conflict(_))
    ));
    quotations::send(&mut tx, &a, q.header.id).await.unwrap();
    // A sent quotation is frozen.
    let edit = quotations::update_draft(
        &mut tx,
        &a,
        q.header.id,
        QuotationInput {
            exchange_rate: None,
            customer_id: w.customer,
            warehouse_id: w.warehouse,
            currency: None,
            valid_until: None,
            notes: None,
            lines: vec![],
        },
    )
    .await;
    assert!(edit.is_err());
    let acc = quotations::accept(&mut tx, &a, q.header.id).await.unwrap();
    assert_eq!(acc.header.status, "accepted");
    let o = orders::from_quotation(&mut tx, &a, q.header.id)
        .await
        .unwrap();
    assert_eq!(
        (
            o.header.status.as_str(),
            o.header.quotation_id,
            o.header.total
        ),
        ("draft", Some(q.header.id), d("7.50"))
    );
    assert_eq!(o.lines[0].quantity, d("3"));
    assert!(matches!(
        orders::from_quotation(&mut tx, &a, q.header.id).await,
        Err(ApiError::Conflict(_))
    ));
    let again = quotations::get(&mut tx, q.header.id).await.unwrap();
    assert_eq!(again.header.sales_order_id, Some(o.header.id));

    // Rejected and expired are end states.
    let mk = |notes: &str| QuotationInput {
        exchange_rate: None,
        customer_id: w.customer,
        warehouse_id: w.warehouse,
        currency: None,
        valid_until: None,
        notes: Some(notes.into()),
        lines: vec![SalesLineInput {
            product_id: w.p1,
            quantity: d("1"),
            unit_price: d("1"),
            tax_code_id: None,
            tax_group_id: None,
        }],
    };
    let r = quotations::create(&mut tx, &a, mk("r"))
        .await
        .unwrap()
        .header
        .id;
    quotations::send(&mut tx, &a, r).await.unwrap();
    assert_eq!(
        quotations::reject(&mut tx, &a, r)
            .await
            .unwrap()
            .header
            .status,
        "rejected"
    );
    assert!(matches!(
        quotations::accept(&mut tx, &a, r).await,
        Err(ApiError::Conflict(_))
    ));
    let e = quotations::create(&mut tx, &a, mk("e"))
        .await
        .unwrap()
        .header
        .id;
    quotations::send(&mut tx, &a, e).await.unwrap();
    assert_eq!(
        quotations::expire(&mut tx, &a, e)
            .await
            .unwrap()
            .header
            .status,
        "expired"
    );
    let page = quotations::list(
        &mut tx,
        &ListParams {
            status: Some("expired".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(page.total, 1);
    // A valid-until date before today is refused.
    let past = quotations::create(
        &mut tx,
        &a,
        QuotationInput {
            exchange_rate: None,
            valid_until: Some(chrono::NaiveDate::from_ymd_opt(2000, 1, 1).unwrap()),
            ..mk("p")
        },
    )
    .await;
    assert!(matches!(past, Err(ApiError::Validation(_))), "{past:?}");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn credit_limit_blocks_confirmation_unless_overridden(pool: PgPool) {
    let w = world(&pool, "A", Some("1000")).await;
    let a = act(w.user);
    confirmed(&pool, &w, "6", "100", false).await; // 600 open
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let o = orders::create(&mut tx, &a, order_input(&w, "5", "100", false))
        .await
        .unwrap()
        .header
        .id;
    let r = orders::confirm(
        &mut tx,
        &a,
        o,
        ConfirmInput {
            override_reason: None,
        },
    )
    .await;
    assert!(
        matches!(&r, Err(ApiError::Conflict(m)) if m.contains("credit limit")),
        "{r:?}"
    );
    // Exactly at the limit is fine: 600 + 400 = 1000.
    let ok = orders::create(&mut tx, &a, order_input(&w, "4", "100", false))
        .await
        .unwrap()
        .header
        .id;
    assert_eq!(
        orders::confirm(
            &mut tx,
            &a,
            ok,
            ConfirmInput {
                override_reason: None
            }
        )
        .await
        .unwrap()
        .header
        .status,
        "confirmed"
    );
    // Over the limit with a reason goes through and the reason is kept.
    let c = orders::confirm(
        &mut tx,
        &a,
        o,
        ConfirmInput {
            override_reason: Some(" CEO approved ".into()),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (
            c.header.status.as_str(),
            c.header.credit_override_reason.as_deref()
        ),
        ("confirmed", Some("CEO approved"))
    );
    let audited: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE action = 'sales_order.confirmed' AND metadata->>'credit_override_reason' = 'CEO approved'")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(audited, 1);
    tx.commit().await.unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn credit_check_counts_only_what_is_still_undelivered(pool: PgPool) {
    let w = world(&pool, "A", Some("1000")).await;
    stock(&pool, &w, "100").await;
    let (o1, l1) = confirmed(&pool, &w, "10", "100", false).await; // 1000 open: at the limit
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    deliveries::create(&mut tx, &act(w.user), o1, deliver(l1, "6"))
        .await
        .unwrap(); // 400 still open
    let o2 = orders::create(&mut tx, &act(w.user), order_input(&w, "6", "100", false))
        .await
        .unwrap()
        .header
        .id;
    assert!(orders::confirm(
        &mut tx,
        &act(w.user),
        o2,
        ConfirmInput {
            override_reason: None
        }
    )
    .await
    .is_ok()); // 400 + 600
    let o3 = orders::create(&mut tx, &act(w.user), order_input(&w, "1", "100", false))
        .await
        .unwrap()
        .header
        .id;
    assert!(matches!(
        orders::confirm(
            &mut tx,
            &act(w.user),
            o3,
            ConfirmInput {
                override_reason: None
            }
        )
        .await,
        Err(ApiError::Conflict(_))
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn delivery_posts_stock_and_can_be_partial(pool: PgPool) {
    let w = world(&pool, "A", None).await;
    stock(&pool, &w, "10").await;
    let (order, line) = confirmed(&pool, &w, "6", "5", false).await;
    let a = act(w.user);
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let d1 = deliveries::create(&mut tx, &a, order, deliver(line, "4"))
        .await
        .unwrap();
    assert_eq!(d1.header.number, "DL-000001");
    assert_eq!(
        orders::get(&mut tx, order).await.unwrap().header.status,
        "partially_delivered"
    );
    // More than is left is refused.
    let r = deliveries::create(&mut tx, &a, order, deliver(line, "3")).await;
    assert!(
        matches!(&r, Err(ApiError::Conflict(m)) if m.contains("only 2")),
        "{r:?}"
    );
    deliveries::create(&mut tx, &a, order, deliver(line, "2"))
        .await
        .unwrap();
    let o = orders::get(&mut tx, order).await.unwrap();
    assert_eq!(
        (o.header.status.as_str(), o.lines[0].delivered_quantity),
        ("delivered", d("6"))
    );
    // A delivered order cannot be delivered again or cancelled.
    assert!(matches!(
        deliveries::create(&mut tx, &a, order, deliver(line, "1")).await,
        Err(ApiError::Conflict(_))
    ));
    assert!(matches!(
        orders::cancel(&mut tx, &a, order).await,
        Err(ApiError::Conflict(_))
    ));
    let moves: Vec<(String, Decimal)> = sqlx::query_as("SELECT movement_type, quantity FROM stock_movements WHERE source_type = 'delivery' ORDER BY quantity")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert_eq!(
        moves,
        vec![
            ("issue".to_string(), d("-4")),
            ("issue".to_string(), d("-2"))
        ]
    );
    assert_eq!(
        deliveries::list(&mut tx, &ListParams::default(), Some(order))
            .await
            .unwrap()
            .total,
        2
    );
    tx.commit().await.unwrap();
    assert_eq!(on_hand(&pool, &w).await, d("4"));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn delivery_cannot_take_stock_reserved_for_others(pool: PgPool) {
    let w = world(&pool, "A", None).await;
    stock(&pool, &w, "10").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    reservations::create(
        &mut tx,
        &act(w.user),
        ReservationInput {
            warehouse_id: w.warehouse,
            product_id: w.p1,
            quantity: d("8"),
            reference: "Job 1".into(),
            needed_by: None,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // 10 on hand, 8 reserved elsewhere: delivering 5 would leave 5 < 8.
    let (order, line) = confirmed(&pool, &w, "5", "1", false).await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = deliveries::create(&mut tx, &act(w.user), order, deliver(line, "5")).await;
    assert!(
        matches!(&r, Err(ApiError::Conflict(m)) if m.contains("reserved")),
        "{r:?}"
    );
    drop(tx); // the failed request rolls back
    assert_eq!(on_hand(&pool, &w).await, d("10"));
    // Delivering what is not reserved is fine.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    deliveries::create(&mut tx, &act(w.user), order, deliver(line, "2"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(on_hand(&pool, &w).await, d("8"));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn an_order_reserves_its_own_stock_and_delivery_uses_it(pool: PgPool) {
    let w = world(&pool, "A", None).await;
    stock(&pool, &w, "10").await;
    let (order, line) = confirmed(&pool, &w, "6", "1", true).await;
    let a = act(w.user);
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert_eq!(
        reservations::reserved(&mut tx, w.p1, w.warehouse)
            .await
            .unwrap(),
        d("6")
    );
    // Another purpose can only reserve what is left.
    let r = reservations::create(
        &mut tx,
        &a,
        ReservationInput {
            warehouse_id: w.warehouse,
            product_id: w.p1,
            quantity: d("5"),
            reference: "Other".into(),
            needed_by: None,
        },
    )
    .await;
    assert!(matches!(r, Err(ApiError::Conflict(_))));
    // Delivering part of it leaves the rest reserved.
    deliveries::create(&mut tx, &a, order, deliver(line, "2"))
        .await
        .unwrap();
    assert_eq!(
        reservations::reserved(&mut tx, w.p1, w.warehouse)
            .await
            .unwrap(),
        d("4")
    );
    // Reversing re-opens the quantities; cancelling then releases the remaining reservation.
    let delivery = deliveries::list(&mut tx, &ListParams::default(), Some(order))
        .await
        .unwrap()
        .items[0]
        .id;
    deliveries::reverse(&mut tx, &a, delivery, "wrong goods")
        .await
        .unwrap();
    orders::cancel(&mut tx, &a, order).await.unwrap();
    assert_eq!(
        reservations::reserved(&mut tx, w.p1, w.warehouse)
            .await
            .unwrap(),
        d("0")
    );
    tx.commit().await.unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn reversal_puts_stock_back_once(pool: PgPool) {
    let w = world(&pool, "A", None).await;
    stock(&pool, &w, "10").await;
    let (order, line) = confirmed(&pool, &w, "6", "1", false).await;
    let a = act(w.user);
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let del = deliveries::create(&mut tx, &a, order, deliver(line, "6"))
        .await
        .unwrap()
        .header
        .id;
    assert_eq!(
        orders::get(&mut tx, order).await.unwrap().header.status,
        "delivered"
    );
    assert!(deliveries::reverse(&mut tx, &a, del, "  ").await.is_err());
    let rev = deliveries::reverse(&mut tx, &a, del, "damaged in transit")
        .await
        .unwrap();
    assert_eq!(
        rev.header.reversal_reason.as_deref(),
        Some("damaged in transit")
    );
    let o = orders::get(&mut tx, order).await.unwrap();
    assert_eq!(
        (o.header.status.as_str(), o.lines[0].delivered_quantity),
        ("confirmed", d("0"))
    );
    let types: Vec<String> = sqlx::query_scalar(
        "SELECT movement_type FROM stock_movements WHERE source_type = 'delivery' AND quantity > 0",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(types, vec!["reversal".to_string()]);
    assert!(matches!(
        deliveries::reverse(&mut tx, &a, del, "again").await,
        Err(ApiError::Conflict(_))
    ));
    // The order can be delivered again.
    deliveries::create(&mut tx, &a, order, deliver(line, "6"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(on_hand(&pool, &w).await, d("4"));
    // The delivery itself is immutable history.
    let upd = sqlx::query("UPDATE deliveries SET notes = 'x'")
        .execute(&pool)
        .await;
    assert!(upd.is_err());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn tenants_cannot_see_each_others_sales_data(pool: PgPool) {
    let a = world(&pool, "A", None).await;
    let b = world(&pool, "B", None).await;
    stock(&pool, &a, "10").await;
    let (order, line) = confirmed(&pool, &a, "2", "1", false).await;
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    let del = deliveries::create(&mut tx, &act(a.user), order, deliver(line, "1"))
        .await
        .unwrap()
        .header
        .id;
    tx.commit().await.unwrap();

    let mut other = begin_tenant(&pool, b.tenant).await.unwrap();
    assert_eq!(
        orders::list(&mut other, &ListParams::default())
            .await
            .unwrap()
            .total,
        0
    );
    assert!(matches!(
        orders::get(&mut other, order).await,
        Err(ApiError::NotFound(_))
    ));
    assert!(matches!(
        deliveries::get(&mut other, del).await,
        Err(ApiError::NotFound(_))
    ));
    // Another tenant's customer cannot be used on an order.
    let r = orders::create(&mut other, &act(b.user), order_input(&a, "1", "1", false)).await;
    assert!(matches!(r, Err(ApiError::Validation(_))), "{r:?}");
    let customers = atlas_master_data::customers::list(&mut other, &Default::default())
        .await
        .unwrap();
    assert_eq!(
        (customers.total, customers.items[0].code.as_str()),
        (1, "C1")
    );
}
