//! Accounts receivable (ADR 0017): partial invoicing, posting, receipts, void by reversal, reports, segregation, isolation.
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_finance::ar::*;
use atlas_finance::journal;
use atlas_finance::payments::{AgingParams, StatementParams};
use atlas_finance::*;
use atlas_inventory::{post, Posting};
use atlas_sales::deliveries::{self, DeliveryInput, DeliveryLineInput};
use atlas_sales::orders::{self, ConfirmInput, OrderInput};
use atlas_sales::{ListParams, SalesLineInput};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::PgPool;
use std::str::FromStr;
use uuid::Uuid;

struct W {
    tenant: Uuid,
    company: Uuid,
    customer: Uuid,
    order: Uuid,
    order_line: Uuid,
    warehouse: Uuid,
    alice: Uuid,
    bob: Uuid,
    carol: Uuid,
    bank: Uuid,
    receivable: Uuid,
    revenue: Uuid,
}

fn d(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}
fn date(s: &str) -> NaiveDate {
    s.parse().unwrap()
}
fn act(id: Uuid) -> Actor<'static> {
    Actor {
        user_id: id,
        request_id: "t",
    }
}

/// Tenant with three users (alice enters, bob posts, carol voids), starter chart, open period 2026-01 and 2026-03, a
/// customer on 30-day terms and a confirmed order of 10 x 5.00 (USD). The AR account mapping is set when `mapped`.
async fn world(pool: &PgPool, name: &str, mapped: bool) -> W {
    let tenant: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap();
    let mut u = Vec::new();
    for s in ["alice", "bob", "carol"] {
        u.push(
            sqlx::query_scalar::<_, Uuid>("INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', $2) RETURNING id")
                .bind(tenant)
                .bind(format!("{name}-{s}"))
                .fetch_one(pool)
                .await
                .unwrap(),
        );
    }
    let (alice, bob, carol) = (u[0], u[1], u[2]);
    let a = act(alice);
    let mut tx = begin_tenant(pool, tenant).await.unwrap();
    let co = atlas_organisation::create_company(
        &mut tx,
        &a,
        atlas_organisation::NewCompany { name: "Co".into() },
    )
    .await
    .unwrap();
    atlas_currency::set_base_currency(&mut tx, &a, co.id, "USD")
        .await
        .unwrap();
    apply_template(&mut tx, &a, co.id).await.unwrap();
    let mut ids = Vec::new();
    for code in ["1100", "1200", "4100"] {
        ids.push(
            sqlx::query_scalar::<_, Uuid>("SELECT id FROM accounts WHERE code = $1")
                .bind(code)
                .fetch_one(&mut *tx)
                .await
                .unwrap(),
        );
    }
    for (n, s, e) in [
        ("2026-01", "2026-01-01", "2026-01-31"),
        ("2026-03", "2026-03-01", "2026-03-31"),
    ] {
        create_period(
            &mut tx,
            &a,
            PeriodInput {
                company_id: co.id,
                name: n.into(),
                start_date: date(s),
                end_date: date(e),
            },
        )
        .await
        .unwrap();
    }
    if mapped {
        atlas_finance::ap::put_account_settings(
            &mut tx,
            &a,
            atlas_finance::ap::AccountSettingsInput {
                company_id: co.id,
                payable_account_id: None,
                grni_account_id: None,
                expense_account_id: None,
                bank_account_id: Some(ids[0]),
                receivable_account_id: Some(ids[1]),
                revenue_account_id: Some(ids[2]),
                fx_gain_account_id: None,
                fx_loss_account_id: None,
            },
        )
        .await
        .unwrap();
    }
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
    let cu = atlas_master_data::customers::create(
        &mut tx,
        &a,
        atlas_master_data::customers::NewCustomer {
            code: "c1".into(),
            name: "Customer".into(),
            email: None,
            phone: None,
            payment_terms_days: Some(30),
            credit_limit: None,
        },
    )
    .await
    .unwrap();
    post(
        &mut tx,
        &Posting {
            product_id: p1.id,
            warehouse_id: wh.id,
            quantity: d("100"),
            movement_type: "receipt",
            source_type: "test",
            source_id: Uuid::new_v4(),
            created_by: alice,
        },
    )
    .await
    .unwrap();
    let o = orders::create(
        &mut tx,
        &a,
        OrderInput {
            order_date: None,
            exchange_rate: None,
            customer_id: cu.id,
            warehouse_id: wh.id,
            currency: Some("USD".into()),
            delivery_date: None,
            notes: None,
            reserve_stock: Some(false),
            lines: vec![SalesLineInput {
                product_id: p1.id,
                quantity: d("10"),
                unit_price: d("5"),
                tax_code_id: None,
                tax_group_id: None,
            }],
        },
    )
    .await
    .unwrap();
    orders::confirm(
        &mut tx,
        &a,
        o.header.id,
        ConfirmInput {
            override_reason: None,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    W {
        tenant,
        company: co.id,
        customer: cu.id,
        order: o.header.id,
        order_line: o.lines[0].id,
        warehouse: wh.id,
        alice,
        bob,
        carol,
        bank: ids[0],
        receivable: ids[1],
        revenue: ids[2],
    }
}

/// Delivers `qty` of the order's line and returns the delivery id.
async fn deliver(pool: &PgPool, w: &W, qty: &str) -> Uuid {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let dl = deliveries::create(
        &mut tx,
        &act(w.alice),
        w.order,
        DeliveryInput {
            delivered_on: None,
            notes: None,
            lines: vec![DeliveryLineInput {
                sales_order_line_id: w.order_line,
                quantity: d(qty),
            }],
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    dl.header.id
}

/// What the API layer does: read the order and its non-reversed deliveries through the sales crate.
async fn facts(pool: &PgPool, w: &W) -> SoFacts {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let o = orders::get(&mut tx, w.order).await.unwrap();
    let page = deliveries::list(&mut tx, &ListParams::default(), Some(w.order))
        .await
        .unwrap();
    let mut lines = Vec::new();
    for h in page.items.iter().filter(|h| h.reversal_reason.is_none()) {
        let dl = deliveries::get(&mut tx, h.id).await.unwrap();
        for l in dl.lines {
            let ol = o
                .lines
                .iter()
                .find(|x| x.id == l.sales_order_line_id)
                .unwrap();
            lines.push(SoFact {
                delivery_id: h.id,
                delivery_number: h.number.clone(),
                sales_order_line_id: l.sales_order_line_id,
                line_no: ol.line_no,
                product_id: l.product_id,
                sku: l.sku,
                product_name: l.product_name,
                delivered: l.quantity,
                unit_price: ol.unit_price,
                tax_code_id: None,
                tax_group_id: None,
            });
        }
    }
    SoFacts {
        sales_order_id: w.order,
        company_id: o.header.company_id,
        customer_id: o.header.customer_id,
        currency: o.header.currency,
        lines,
    }
}

fn input(w: &W, dl: Uuid, qty: &str, rate: Option<&str>) -> CustomerInvoiceInput {
    CustomerInvoiceInput {
        exchange_rate: None,
        sales_order_id: w.order,
        invoice_date: date("2026-01-10"),
        due_date: None,
        lines: vec![CustomerInvoiceLineInput {
            delivery_id: dl,
            sales_order_line_id: w.order_line,
            quantity: d(qty),
            tax_rate: rate.map(d),
            tax_code_id: None,
            tax_group_id: None,
        }],
    }
}

async fn invoice(
    pool: &PgPool,
    w: &W,
    dl: Uuid,
    qty: &str,
    rate: Option<&str>,
) -> Result<CustomerInvoice, ApiError> {
    let f = facts(pool, w).await;
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let r = create_invoice(&mut tx, &act(w.alice), input(w, dl, qty, rate), &f).await;
    if r.is_ok() {
        tx.commit().await.unwrap();
    }
    r
}

async fn post_inv(pool: &PgPool, w: &W, id: Uuid, by: Uuid) -> Result<CustomerInvoice, ApiError> {
    let f = facts(pool, w).await;
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let r = post_invoice(&mut tx, &act(by), id, &f).await;
    if r.is_ok() {
        tx.commit().await.unwrap();
    }
    r
}

async fn receipt(
    pool: &PgPool,
    w: &W,
    inv: Uuid,
    amount: &str,
) -> Result<CustomerReceipt, ApiError> {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let r = create_receipt(
        &mut tx,
        &act(w.alice),
        CustomerReceiptInput {
            customer_id: w.customer,
            receipt_date: date("2026-01-20"),
            reference: Some("BANK-1".into()),
            allocations: vec![ReceiptAllocationInput {
                invoice_id: inv,
                amount: d(amount),
            }],
        },
    )
    .await;
    if r.is_ok() {
        tx.commit().await.unwrap();
    }
    r
}

async fn post_rc(pool: &PgPool, w: &W, id: Uuid, by: Uuid) -> Result<CustomerReceipt, ApiError> {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let r = post_receipt(&mut tx, &act(by), id).await;
    if r.is_ok() {
        tx.commit().await.unwrap();
    }
    r
}

async fn billing_of(pool: &PgPool, w: &W) -> OrderBilling {
    let f = facts(pool, w).await;
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    billing(&mut tx, &f).await.unwrap()
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn partial_invoicing_never_exceeds_delivered(pool: PgPool) {
    let w = world(&pool, "A", true).await;
    let d1 = deliver(&pool, &w, "6").await;
    assert_eq!(billing_of(&pool, &w).await.status, "not_invoiced");
    // Delivered 6: 4 + 2 fit, the next piece does not, and neither does a first invoice above what is delivered.
    let err = invoice(&pool, &w, d1, "7", None).await.unwrap_err();
    assert!(matches!(err, ApiError::Conflict(_)), "{err:?}");
    let i1 = invoice(&pool, &w, d1, "4", None).await.unwrap();
    // A draft carries a placeholder; the legal number is taken when it is posted (ADR 0029).
    assert!(
        i1.header.number.starts_with("DRAFT-"),
        "{}",
        i1.header.number
    );
    assert_eq!(i1.header.total, d("20.00"));
    // Due date defaults to the invoice date plus the customer's 30 days.
    assert_eq!(i1.header.due_date, date("2026-02-09"));
    assert_eq!(billing_of(&pool, &w).await.status, "partly_invoiced");
    let err = invoice(&pool, &w, d1, "3", None).await.unwrap_err();
    assert!(matches!(err, ApiError::Conflict(_)), "{err:?}");
    invoice(&pool, &w, d1, "2", None).await.unwrap();
    let b = billing_of(&pool, &w).await;
    assert_eq!(b.status, "invoiced");
    assert_eq!(
        (
            b.lines[0].delivered,
            b.lines[0].invoiced,
            b.lines[0].remaining
        ),
        (d("6"), d("6"), d("0"))
    );
    assert!(matches!(
        invoice(&pool, &w, d1, "1", None).await,
        Err(ApiError::Conflict(_))
    ));
    // A second delivery opens new room; a delivery line that does not exist is refused.
    let d2 = deliver(&pool, &w, "4").await;
    assert!(matches!(
        invoice(&pool, &w, Uuid::new_v4(), "1", None).await,
        Err(ApiError::Validation(_))
    ));
    invoice(&pool, &w, d2, "4", None).await.unwrap();
    let b = billing_of(&pool, &w).await;
    assert_eq!((b.status.as_str(), b.invoices.len()), ("invoiced", 3));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn posting_writes_a_balanced_journal_on_the_mapped_accounts(pool: PgPool) {
    let w = world(&pool, "A", true).await;
    let d1 = deliver(&pool, &w, "6").await;
    // 4 x 5.00 = 20.00 plus 10% carried as data = 22.00.
    let inv = invoice(&pool, &w, d1, "4", Some("10")).await.unwrap();
    let h = &inv.header;
    assert_eq!(
        (h.subtotal, h.tax_total, h.total, h.status.as_str()),
        (d("20.00"), d("2.00"), d("22.00"), "draft")
    );
    assert_eq!(inv.lines[0].tax_rate, d("10"));
    assert_eq!(inv.lines[0].delivery_number, "DL-000001");
    // The person who entered it cannot post it.
    let err = post_inv(&pool, &w, h.id, w.alice).await.unwrap_err();
    assert!(matches!(err, ApiError::Conflict(_)), "{err:?}");
    let posted = post_inv(&pool, &w, h.id, w.bob).await.unwrap();
    assert_eq!(
        (
            posted.header.status.as_str(),
            posted.header.payment_status.as_deref()
        ),
        ("posted", Some("unpaid"))
    );
    assert_eq!(posted.header.open, d("22.00"));
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let je = journal::get(&mut tx, posted.header.journal_entry_id.unwrap())
        .await
        .unwrap();
    assert_eq!(je.header.status, "posted");
    let debit: Decimal = je.lines.iter().map(|l| l.debit).sum();
    let credit: Decimal = je.lines.iter().map(|l| l.credit).sum();
    assert_eq!((debit, credit), (d("22.00"), d("22.00")));
    let dr = je.lines.iter().find(|l| l.debit > Decimal::ZERO).unwrap();
    let cr = je.lines.iter().find(|l| l.credit > Decimal::ZERO).unwrap();
    assert_eq!((dr.account_id, cr.account_id), (w.receivable, w.revenue));
    let audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action IN ('customer_invoice.created', 'customer_invoice.posted')",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(audits, 2);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn posting_refuses_while_accounts_are_unmapped_or_a_delivery_was_reversed(pool: PgPool) {
    let w = world(&pool, "A", false).await;
    let d1 = deliver(&pool, &w, "6").await;
    let inv = invoice(&pool, &w, d1, "4", None).await.unwrap();
    let err = post_inv(&pool, &w, inv.header.id, w.bob).await.unwrap_err();
    assert!(
        matches!(&err, ApiError::Conflict(m) if m.contains("receivable")),
        "{err:?}"
    );
    // Map, then reverse the delivery: the draft no longer has delivered goods behind it.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    atlas_finance::ap::put_account_settings(
        &mut tx,
        &act(w.alice),
        atlas_finance::ap::AccountSettingsInput {
            company_id: w.company,
            payable_account_id: None,
            grni_account_id: None,
            expense_account_id: None,
            bank_account_id: Some(w.bank),
            receivable_account_id: Some(w.receivable),
            revenue_account_id: Some(w.revenue),
            fx_gain_account_id: None,
            fx_loss_account_id: None,
        },
    )
    .await
    .unwrap();
    deliveries::reverse(&mut tx, &act(w.alice), d1, "wrong goods")
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let err = post_inv(&pool, &w, inv.header.id, w.bob).await.unwrap_err();
    assert!(matches!(err, ApiError::Conflict(_)), "{err:?}");
    // And a reversed delivery cannot be invoiced at all.
    assert!(invoice(&pool, &w, d1, "1", None).await.is_err());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn receipts_apply_partially_and_overpayment_is_refused(pool: PgPool) {
    let w = world(&pool, "A", true).await;
    let d1 = deliver(&pool, &w, "6").await;
    let inv = invoice(&pool, &w, d1, "4", Some("10")).await.unwrap();
    post_inv(&pool, &w, inv.header.id, w.bob).await.unwrap();
    // Overpayment and a draft invoice are refused.
    let err = receipt(&pool, &w, inv.header.id, "22.01")
        .await
        .unwrap_err();
    assert!(matches!(err, ApiError::Conflict(_)), "{err:?}");
    let draft = invoice(&pool, &w, d1, "2", None).await.unwrap();
    assert!(matches!(
        receipt(&pool, &w, draft.header.id, "1").await,
        Err(ApiError::Conflict(_))
    ));
    // A draft receipt collects nothing yet; posting needs a different person.
    let r1 = receipt(&pool, &w, inv.header.id, "10.00").await.unwrap();
    assert!(
        r1.header.number.starts_with("DRAFT-"),
        "{}",
        r1.header.number
    );
    assert_eq!(r1.header.status, "draft");
    assert!(matches!(
        post_rc(&pool, &w, r1.header.id, w.alice).await,
        Err(ApiError::Conflict(_))
    ));
    let r1 = post_rc(&pool, &w, r1.header.id, w.bob).await.unwrap();
    assert_eq!(r1.header.number, "RC-2026-000001");
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let je = journal::get(&mut tx, r1.header.journal_entry_id.unwrap())
        .await
        .unwrap();
    let dr = je.lines.iter().find(|l| l.debit > Decimal::ZERO).unwrap();
    let cr = je.lines.iter().find(|l| l.credit > Decimal::ZERO).unwrap();
    assert_eq!(
        (dr.account_id, cr.account_id, dr.debit),
        (w.bank, w.receivable, d("10.00"))
    );
    let h = get_invoice(&mut tx, inv.header.id).await.unwrap().header;
    assert_eq!(
        (h.payment_status.as_deref(), h.paid, h.open),
        (Some("partially_paid"), d("10.00"), d("12.00"))
    );
    drop(tx);
    // 12.01 would overpay the rest; exactly 12.00 settles it.
    assert!(matches!(
        receipt(&pool, &w, inv.header.id, "12.01").await,
        Err(ApiError::Conflict(_))
    ));
    let r2 = receipt(&pool, &w, inv.header.id, "12.00").await.unwrap();
    // Two drafts racing for the same balance: the second to post is refused.
    let r3 = receipt(&pool, &w, inv.header.id, "12.00").await.unwrap();
    post_rc(&pool, &w, r2.header.id, w.bob).await.unwrap();
    assert!(matches!(
        post_rc(&pool, &w, r3.header.id, w.bob).await,
        Err(ApiError::Conflict(_))
    ));
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let h = get_invoice(&mut tx, inv.header.id).await.unwrap().header;
    assert_eq!(
        (h.payment_status.as_deref(), h.open),
        (Some("paid"), d("0"))
    );
    // A paid invoice cannot be voided.
    let err = void_invoice(
        &mut tx,
        &act(w.carol),
        inv.header.id,
        VoidInput { entry_date: None },
    )
    .await
    .unwrap_err();
    assert!(matches!(err, ApiError::Conflict(_)), "{err:?}");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn void_reverses_by_linked_entry_and_releases_the_quantity(pool: PgPool) {
    let w = world(&pool, "A", true).await;
    let d1 = deliver(&pool, &w, "6").await;
    let inv = invoice(&pool, &w, d1, "6", None).await.unwrap();
    post_inv(&pool, &w, inv.header.id, w.bob).await.unwrap();
    assert_eq!(billing_of(&pool, &w).await.status, "invoiced");
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    // The poster cannot void their own posting; a draft cannot be voided.
    let err = void_invoice(
        &mut tx,
        &act(w.bob),
        inv.header.id,
        VoidInput { entry_date: None },
    )
    .await
    .unwrap_err();
    assert!(matches!(err, ApiError::Conflict(_)), "{err:?}");
    let v = void_invoice(
        &mut tx,
        &act(w.carol),
        inv.header.id,
        VoidInput {
            entry_date: Some(date("2026-01-15")),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (v.header.status.as_str(), v.header.payment_status.clone()),
        ("void", None)
    );
    // The void is the credit note and takes its own number; the invoice keeps its number.
    assert_eq!(
        v.header.credit_note_number.as_deref(),
        Some("CN-2026-000001")
    );
    assert!(
        v.header.number.starts_with("CI-2026-"),
        "{}",
        v.header.number
    );
    let rev = journal::get(&mut tx, v.header.void_entry_id.unwrap())
        .await
        .unwrap();
    assert_eq!(rev.header.reverses_id, v.header.journal_entry_id);
    assert_eq!(rev.header.status, "posted");
    let orig = journal::get(&mut tx, v.header.journal_entry_id.unwrap())
        .await
        .unwrap();
    assert_eq!(orig.header.reversed_by_id, Some(rev.header.id));
    // Voiding twice is refused, and the quantity is free to invoice again.
    assert!(matches!(
        void_invoice(
            &mut tx,
            &act(w.carol),
            inv.header.id,
            VoidInput { entry_date: None }
        )
        .await,
        Err(ApiError::Conflict(_))
    ));
    tx.commit().await.unwrap();
    assert_eq!(billing_of(&pool, &w).await.status, "not_invoiced");
    invoice(&pool, &w, d1, "6", None).await.unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn aging_and_statement_follow_invoices_receipts_and_voids(pool: PgPool) {
    let w = world(&pool, "A", true).await;
    let d1 = deliver(&pool, &w, "10").await;
    let i1 = invoice(&pool, &w, d1, "4", None).await.unwrap(); // 20.00, due 2026-02-09
    let i2 = invoice(&pool, &w, d1, "6", None).await.unwrap(); // 30.00
    post_inv(&pool, &w, i1.header.id, w.bob).await.unwrap();
    post_inv(&pool, &w, i2.header.id, w.bob).await.unwrap();
    let r = receipt(&pool, &w, i1.header.id, "5.00").await.unwrap();
    post_rc(&pool, &w, r.header.id, w.bob).await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let ag = aging(
        &mut tx,
        &AgingParams {
            company_id: w.company,
            as_of: Some(date("2026-03-01")),
        },
    )
    .await
    .unwrap();
    // Due 2026-02-09, so 20 days overdue on 2026-03-01 (the 1-30 bucket); open = 15.00 + 30.00.
    assert_eq!(ag.items.len(), 2);
    assert_eq!(ag.rows.len(), 1);
    assert_eq!(
        (ag.rows[0].days_1_30, ag.rows[0].total),
        (d("45.00"), d("45.00"))
    );
    let early = aging(
        &mut tx,
        &AgingParams {
            company_id: w.company,
            as_of: Some(date("2026-01-15")),
        },
    )
    .await
    .unwrap();
    assert_eq!(early.rows[0].current, d("45.00"));
    let st = statement(
        &mut tx,
        w.customer,
        &StatementParams {
            company_id: w.company,
            currency: "USD".into(),
            from: date("2026-01-01"),
            to: date("2026-01-31"),
        },
    )
    .await
    .unwrap();
    let kinds: Vec<_> = st
        .lines
        .iter()
        .map(|l| (l.kind.as_str(), l.balance))
        .collect();
    assert_eq!(
        kinds,
        vec![
            ("invoice", d("20.00")),
            ("invoice", d("50.00")),
            ("receipt", d("45.00"))
        ]
    );
    assert_eq!(
        (st.opening_balance, st.closing_balance),
        (d("0"), d("45.00"))
    );
    // Later range: the opening balance carries what was owed before it.
    let later = statement(
        &mut tx,
        w.customer,
        &StatementParams {
            company_id: w.company,
            currency: "USD".into(),
            from: date("2026-02-01"),
            to: date("2026-02-28"),
        },
    )
    .await
    .unwrap();
    assert_eq!((later.opening_balance, later.lines.len()), (d("45.00"), 0));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn another_tenant_sees_and_changes_nothing(pool: PgPool) {
    let a = world(&pool, "A", true).await;
    let b = world(&pool, "B", true).await;
    let d1 = deliver(&pool, &a, "6").await;
    let inv = invoice(&pool, &a, d1, "4", None).await.unwrap();
    post_inv(&pool, &a, inv.header.id, a.bob).await.unwrap();
    let r = receipt(&pool, &a, inv.header.id, "5.00").await.unwrap();
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert!(matches!(
        get_invoice(&mut tx, inv.header.id).await,
        Err(ApiError::NotFound(_))
    ));
    assert!(matches!(
        get_receipt(&mut tx, r.header.id).await,
        Err(ApiError::NotFound(_))
    ));
    let page = list_invoices(&mut tx, &CustomerInvoiceListParams::default())
        .await
        .unwrap();
    assert_eq!(page.total, 0);
    assert!(matches!(
        void_invoice(
            &mut tx,
            &act(b.carol),
            inv.header.id,
            VoidInput { entry_date: None }
        )
        .await,
        Err(ApiError::NotFound(_))
    ));
    // The warehouse of A is not B's: facts built for A's order cannot create an invoice in B.
    let _ = a.warehouse;
    let f = facts(&pool, &a).await;
    let err = create_invoice(&mut tx, &act(b.alice), input(&a, d1, "1", None), &f).await;
    assert!(err.is_err());
}

/// ADR 0030: an invoice in USD for a company whose base is EUR posts in EUR from the invoice's frozen rate, balanced.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_foreign_currency_invoice_posts_in_the_base_currency_and_balances(pool: PgPool) {
    let w = world(&pool, "A", true).await;
    // The order is USD; the company's ledger currency becomes EUR (nothing is posted yet).
    {
        let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
        atlas_currency::set_base_currency(&mut tx, &act(w.alice), w.company, "EUR")
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let d1 = deliver(&pool, &w, "6").await;
    // 3 x 5.00 = 15.00 plus 7% carried as data = 16.05 USD, at 0.9137 EUR per USD.
    let f = facts(&pool, &w).await;
    let mut inp = input(&w, d1, "3", Some("7"));
    inp.exchange_rate = Some(d("0.9137"));
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let inv = create_invoice(&mut tx, &act(w.alice), inp, &f)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let h = &inv.header;
    assert_eq!(
        (h.currency.as_str(), h.base_currency.as_str()),
        ("USD", "EUR")
    );
    assert_eq!(
        (h.total, h.exchange_rate, h.base_total),
        (d("16.05"), d("0.9137"), d("14.66"))
    );
    let posted = post_inv(&pool, &w, h.id, w.bob).await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let je = journal::get(&mut tx, posted.header.journal_entry_id.unwrap())
        .await
        .unwrap();
    // The entry is in the company's currency, 16.05 * 0.9137 = 14.664885 -> 14.66, and balances exactly.
    assert_eq!(je.header.currency, "EUR");
    let debit: Decimal = je.lines.iter().map(|l| l.debit).sum();
    let credit: Decimal = je.lines.iter().map(|l| l.credit).sum();
    assert_eq!((debit, credit), (d("14.66"), d("14.66")));
    // The document keeps its own amounts and rate; the rate is frozen.
    assert_eq!(
        (posted.header.total, posted.header.currency.as_str()),
        (d("16.05"), "USD")
    );
    assert!(
        sqlx::query("UPDATE customer_invoices SET exchange_rate = 2 WHERE id = $1")
            .bind(h.id)
            .execute(&mut *tx)
            .await
            .is_err()
    );
    drop(tx);
    // A foreign invoice can be collected (ADR 0033), but posting needs a rate for the receipt date: none exists here, so refused.
    let rc = receipt(&pool, &w, h.id, "5").await.unwrap();
    let err = post_rc(&pool, &w, rc.header.id, w.bob).await.unwrap_err();
    assert!(matches!(err, ApiError::Validation(_)), "{err:?}");
    // The void mirrors the base-currency entry.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let v = void_invoice(
        &mut tx,
        &act(w.carol),
        h.id,
        VoidInput {
            entry_date: Some(date("2026-01-15")),
        },
    )
    .await
    .unwrap();
    let rev = journal::get(&mut tx, v.header.void_entry_id.unwrap())
        .await
        .unwrap();
    assert_eq!(rev.header.currency, "EUR");
}

/// A foreign draft whose rate was never set (still 1) is not posted; setting it on the draft fixes that, and a posted one is frozen.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_foreign_invoice_at_rate_one_is_refused_at_posting(pool: PgPool) {
    let w = world(&pool, "A", true).await;
    {
        let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
        atlas_currency::set_base_currency(&mut tx, &act(w.alice), w.company, "EUR")
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let d1 = deliver(&pool, &w, "6").await;
    let inv = invoice(&pool, &w, d1, "3", None).await.unwrap();
    assert_eq!(inv.header.exchange_rate, Decimal::ONE);
    let err = post_inv(&pool, &w, inv.header.id, w.bob).await.unwrap_err();
    assert!(matches!(err, ApiError::Conflict(_)), "{err:?}");
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = atlas_currency::set_document_rate(
        &mut tx,
        &act(w.alice),
        atlas_currency::DocKind::CustomerInvoice,
        inv.header.id,
        d("0.9"),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(r, d("0.9"));
    let posted = post_inv(&pool, &w, inv.header.id, w.bob).await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let err = atlas_currency::set_document_rate(
        &mut tx,
        &act(w.alice),
        atlas_currency::DocKind::CustomerInvoice,
        posted.header.id,
        d("0.8"),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, ApiError::Conflict(_)), "{err:?}");
}

/// ADR 0033: a USD invoice booked at 83.50 INR is collected in two parts at 84.20 (gain) and 82.00 (loss); each entry balances
/// in INR and the difference lands on the gain or loss account. Without those accounts posting is refused.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn collecting_a_foreign_invoice_books_realised_gain_and_loss(pool: PgPool) {
    let w = world(&pool, "A", true).await;
    {
        let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
        atlas_currency::set_base_currency(&mut tx, &act(w.alice), w.company, "INR")
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let rate = |r: &'static str| {
        let (pool, w) = (pool.clone(), (w.tenant, w.alice));
        async move {
            let mut tx = begin_tenant(&pool, w.0).await.unwrap();
            atlas_currency::add_rate(
                &mut tx,
                &act(w.1),
                atlas_currency::RateInput {
                    from_currency: "USD".into(),
                    to_currency: "INR".into(),
                    rate: d(r),
                    rate_date: date("2026-01-20"),
                },
                date("2026-12-13"),
            )
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }
    };
    let d1 = deliver(&pool, &w, "10").await;
    let f = facts(&pool, &w).await;
    let mut inp = input(&w, d1, "10", None);
    inp.exchange_rate = Some(d("83.50"));
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let inv = create_invoice(&mut tx, &act(w.alice), inp, &f)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(inv.header.base_total, d("4175.00")); // 50.00 USD * 83.50
    post_inv(&pool, &w, inv.header.id, w.bob).await.unwrap();

    // 20.00 USD collected at 84.20: booked 1670.00, received 1684.00, gain 14.00. No gain account yet: refused.
    rate("84.20").await;
    let rc1 = receipt(&pool, &w, inv.header.id, "20").await.unwrap();
    let err = post_rc(&pool, &w, rc1.header.id, w.bob).await.unwrap_err();
    assert!(
        matches!(&err, ApiError::Conflict(m) if m.contains("exchange gain")),
        "{err}"
    );
    {
        let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
        let ids: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM accounts WHERE code IN ('4100', '5200') ORDER BY code",
        )
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        let cur = atlas_finance::ap::get_account_settings(&mut tx, w.company)
            .await
            .unwrap();
        atlas_finance::ap::put_account_settings(
            &mut tx,
            &act(w.alice),
            atlas_finance::ap::AccountSettingsInput {
                company_id: w.company,
                payable_account_id: cur.payable_account_id,
                grni_account_id: cur.grni_account_id,
                expense_account_id: cur.expense_account_id,
                bank_account_id: cur.bank_account_id,
                receivable_account_id: cur.receivable_account_id,
                revenue_account_id: cur.revenue_account_id,
                fx_gain_account_id: Some(ids[0]),
                fx_loss_account_id: Some(ids[1]),
            },
        )
        .await
        .unwrap();
        // Preview: same numbers as the posting will use, nothing written.
        let st = atlas_finance::fx::settlement(
            &mut tx,
            atlas_finance::fx::Side::Receipt,
            w.company,
            date("2026-01-20"),
            &[(inv.header.id, d("20"))],
        )
        .await
        .unwrap();
        assert_eq!(
            (st.booked_total, st.settled_total, st.difference),
            (d("1670.00"), d("1684.00"), d("14.00"))
        );
        tx.commit().await.unwrap();
    }
    let p1 = post_rc(&pool, &w, rc1.header.id, w.bob).await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let e = journal::get(&mut tx, p1.header.journal_entry_id.unwrap())
        .await
        .unwrap();
    assert_eq!(e.header.currency, "INR");
    let of = |a: Uuid| {
        e.lines
            .iter()
            .find(|l| l.account_id == a)
            .map(|l| (l.debit, l.credit))
    };
    assert_eq!(of(w.bank), Some((d("1684.00"), d("0"))));
    assert_eq!(of(w.receivable), Some((d("0"), d("1670.00"))));
    assert_eq!(e.lines.len(), 3);
    let gain = e.lines.iter().find(|l| l.credit == d("14.00")).unwrap();
    assert_eq!(gain.description.as_deref(), Some("exchange gain"));
    drop(tx);

    // The remaining 30.00 USD at 82.00 (the newest row of the day wins): booked 2505.00, received 2460.00, loss 45.00.
    rate("82.00").await;
    let rc2 = receipt(&pool, &w, inv.header.id, "30").await.unwrap();
    let p2 = post_rc(&pool, &w, rc2.header.id, w.bob).await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let e = journal::get(&mut tx, p2.header.journal_entry_id.unwrap())
        .await
        .unwrap();
    let of = |a: Uuid| {
        e.lines
            .iter()
            .find(|l| l.account_id == a)
            .map(|l| (l.debit, l.credit))
    };
    assert_eq!(of(w.bank), Some((d("2460.00"), d("0"))));
    assert_eq!(of(w.receivable), Some((d("0"), d("2505.00"))));
    let loss = e.lines.iter().find(|l| l.debit == d("45.00")).unwrap();
    assert_eq!(loss.description.as_deref(), Some("exchange loss"));
    let (dr, cr): (Decimal, Decimal) = (
        e.lines.iter().map(|l| l.debit).sum(),
        e.lines.iter().map(|l| l.credit).sum(),
    );
    assert_eq!(dr, cr);
    // Together the receivable booked at 4175.00 is cleared exactly (1670.00 + 2505.00).
    assert_eq!(d("1670.00") + d("2505.00"), inv.header.base_total);
}

/// ADR 0033: three partial collections of an invoice at an awkward rate book exactly the invoice's posted base value to the
/// receivable (no residue), whatever the rounding of each part.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn partial_collections_clear_the_receivable_exactly(pool: PgPool) {
    let w = world(&pool, "A", true).await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    atlas_currency::set_base_currency(&mut tx, &act(w.alice), w.company, "INR")
        .await
        .unwrap();
    let ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM accounts WHERE code IN ('4100', '5200') ORDER BY code")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    let cur = atlas_finance::ap::get_account_settings(&mut tx, w.company)
        .await
        .unwrap();
    atlas_finance::ap::put_account_settings(
        &mut tx,
        &act(w.alice),
        atlas_finance::ap::AccountSettingsInput {
            company_id: w.company,
            payable_account_id: cur.payable_account_id,
            grni_account_id: cur.grni_account_id,
            expense_account_id: cur.expense_account_id,
            bank_account_id: cur.bank_account_id,
            receivable_account_id: cur.receivable_account_id,
            revenue_account_id: cur.revenue_account_id,
            fx_gain_account_id: Some(ids[0]),
            fx_loss_account_id: Some(ids[1]),
        },
    )
    .await
    .unwrap();
    atlas_currency::add_rate(
        &mut tx,
        &act(w.alice),
        atlas_currency::RateInput {
            from_currency: "USD".into(),
            to_currency: "INR".into(),
            rate: d("84.20"),
            rate_date: date("2026-01-20"),
        },
        date("2026-12-13"),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let d1 = deliver(&pool, &w, "10").await;
    let f = facts(&pool, &w).await;
    let mut inp = input(&w, d1, "10", None);
    inp.exchange_rate = Some(d("83.4567"));
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let inv = create_invoice(&mut tx, &act(w.alice), inp, &f)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(inv.header.base_total, d("4172.84")); // 50.00 * 83.4567 = 4172.835
    post_inv(&pool, &w, inv.header.id, w.bob).await.unwrap();
    let mut cleared = Decimal::ZERO;
    for part in ["20", "20", "10"] {
        let rc = receipt(&pool, &w, inv.header.id, part).await.unwrap();
        let p = post_rc(&pool, &w, rc.header.id, w.bob).await.unwrap();
        let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
        let e = journal::get(&mut tx, p.header.journal_entry_id.unwrap())
            .await
            .unwrap();
        cleared += e
            .lines
            .iter()
            .filter(|l| l.account_id == w.receivable)
            .map(|l| l.credit)
            .sum::<Decimal>();
    }
    // 1669.13 + 1669.14 + 834.57: the last part takes the rounding, so the whole invoice clears.
    assert_eq!(cleared, inv.header.base_total);
}

/// ADR 0033: revaluing an open USD receivable books the unrealised difference, the reversal the next day undoes it exactly, and
/// the same day cannot be revalued twice.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn revaluation_then_reversal_nets_to_zero(pool: PgPool) {
    let w = world(&pool, "A", true).await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    atlas_currency::set_base_currency(&mut tx, &act(w.alice), w.company, "INR")
        .await
        .unwrap();
    let ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM accounts WHERE code IN ('4100', '5200') ORDER BY code")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    let cur = atlas_finance::ap::get_account_settings(&mut tx, w.company)
        .await
        .unwrap();
    atlas_finance::ap::put_account_settings(
        &mut tx,
        &act(w.alice),
        atlas_finance::ap::AccountSettingsInput {
            company_id: w.company,
            payable_account_id: cur.payable_account_id,
            grni_account_id: cur.grni_account_id,
            expense_account_id: cur.expense_account_id,
            bank_account_id: cur.bank_account_id,
            receivable_account_id: cur.receivable_account_id,
            revenue_account_id: cur.revenue_account_id,
            fx_gain_account_id: Some(ids[0]),
            fx_loss_account_id: Some(ids[1]),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let d1 = deliver(&pool, &w, "10").await;
    let f = facts(&pool, &w).await;
    let mut inp = input(&w, d1, "10", None);
    inp.exchange_rate = Some(d("83.50"));
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let inv = create_invoice(&mut tx, &act(w.alice), inp, &f)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    post_inv(&pool, &w, inv.header.id, w.bob).await.unwrap();
    let day = date("2026-03-30");
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    // No rate yet: a clear refusal, nothing written.
    let err = atlas_finance::reval::preview(&mut tx, w.company, day)
        .await
        .unwrap_err();
    assert!(matches!(err, ApiError::Validation(_)), "{err:?}");
    atlas_currency::add_rate(
        &mut tx,
        &act(w.alice),
        atlas_currency::RateInput {
            from_currency: "USD".into(),
            to_currency: "INR".into(),
            rate: d("84.20"),
            rate_date: day,
        },
        date("2026-12-13"),
    )
    .await
    .unwrap();
    // 50.00 USD: booked 4175.00, now 4210.00, an unrealised gain of 35.00. The preview posts nothing.
    let pv = atlas_finance::reval::preview(&mut tx, w.company, day)
        .await
        .unwrap();
    assert_eq!(
        (
            pv.lines.len(),
            pv.booked_total,
            pv.new_total,
            pv.difference_total
        ),
        (1, d("4175.00"), d("4210.00"), d("35.00"))
    );
    assert!(pv.accounts_configured && pv.already_posted.is_none());
    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM journal_entries")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let r = atlas_finance::reval::post(&mut tx, &act(w.carol), w.company, day)
        .await
        .unwrap();
    assert_eq!(r.reversal_date, date("2026-03-31"));
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM journal_entries")
            .fetch_one(&mut *tx)
            .await
            .unwrap(),
        before + 2
    );
    let e = journal::get(&mut tx, r.entry_id).await.unwrap();
    assert_eq!(
        (e.header.currency.as_str(), e.header.status.as_str()),
        ("INR", "posted")
    );
    let of = |a: Uuid| {
        e.lines
            .iter()
            .find(|l| l.account_id == a)
            .map(|l| (l.debit, l.credit))
    };
    assert_eq!(of(w.receivable), Some((d("35.00"), d("0"))));
    assert_eq!(of(ids[0]), Some((d("0"), d("35.00"))));
    let rev = journal::get(&mut tx, r.reversal_entry_id).await.unwrap();
    assert_eq!(
        (rev.header.entry_date, rev.header.reverses_id),
        (date("2026-03-31"), Some(r.entry_id))
    );
    // Every account nets to zero across the pair.
    let nets: Vec<Decimal> = sqlx::query_scalar(
        "SELECT sum(debit - credit) FROM journal_lines WHERE entry_id IN ($1, $2) GROUP BY account_id",
    )
    .bind(r.entry_id)
    .bind(r.reversal_entry_id)
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert!(!nets.is_empty() && nets.iter().all(|n| n.is_zero()));
    // The day is done.
    let again = atlas_finance::reval::post(&mut tx, &act(w.carol), w.company, day)
        .await
        .unwrap_err();
    assert!(matches!(again, ApiError::Conflict(_)), "{again:?}");
}
