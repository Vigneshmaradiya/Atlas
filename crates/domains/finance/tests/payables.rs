//! Accounts payable (ADR 0015): three-way match, posting, payments, aging, statement, segregation and tenant isolation.
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_finance::ap::*;
use atlas_finance::journal;
use atlas_finance::payments::*;
use atlas_finance::*;
use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::PgPool;
use std::str::FromStr;
use uuid::Uuid;

struct W {
    tenant: Uuid,
    company: Uuid,
    supplier: Uuid,
    po: Uuid,
    alice: Uuid,
    bob: Uuid,
    carol: Uuid,
    payable: Uuid,
    grni: Uuid,
    expense: Uuid,
    bank: Uuid,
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

/// Tenant with three users (alice enters, bob posts, carol cancels), chart, open period 2026-01 (and 2026-03), account
/// mapping, and an approved order of 100 x 2.00 at 10% tax with 60 received. Committed.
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
    atlas_currency::set_base_currency(&mut tx, &a, co.id, "EUR")
        .await
        .unwrap();
    apply_template(&mut tx, &a, co.id).await.unwrap();
    let header: Uuid = sqlx::query_scalar("SELECT id FROM accounts WHERE code = '2000'")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let grni = create_account(
        &mut tx,
        &a,
        AccountInput {
            company_id: co.id,
            code: "2200".into(),
            name: "GRNI".into(),
            account_type: "liability".into(),
            postable: true,
            parent_id: Some(header),
            requires_cost_centre: false,
        },
    )
    .await
    .unwrap()
    .id;
    let mut ids = Vec::new();
    for code in ["2100", "5200", "1100"] {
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
        put_account_settings(
            &mut tx,
            &a,
            AccountSettingsInput {
                company_id: co.id,
                payable_account_id: Some(ids[0]),
                grni_account_id: Some(grni),
                expense_account_id: Some(ids[1]),
                bank_account_id: Some(ids[2]),
                receivable_account_id: None,
                revenue_account_id: None,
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
    let sup = atlas_master_data::create_supplier(
        &mut tx,
        &a,
        atlas_master_data::NewSupplier {
            extensions: None,
            code: "S1".into(),
            name: "Supplier".into(),
            email: None,
            phone: None,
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
    let po = atlas_procurement::create(
        &mut tx,
        &a,
        atlas_procurement::PurchaseOrderInput {
            order_date: None,
            exchange_rate: None,
            supplier_id: sup.id,
            warehouse_id: wh.id,
            currency: Some("EUR".into()),
            expected_date: None,
            notes: None,
            extensions: None,
            lines: vec![atlas_procurement::NewLine {
                product_id: p1.id,
                quantity: d("100"),
                unit_price: d("2"),
                tax_rate: Some(d("10")),
                unit_id: None,
                extensions: None,
                tax_code_id: None,
                tax_group_id: None,
            }],
        },
    )
    .await
    .unwrap();
    atlas_procurement::approve(&mut tx, &act(bob), po.header.id)
        .await
        .unwrap();
    atlas_procurement::receive(
        &mut tx,
        &a,
        po.header.id,
        "key-1",
        atlas_procurement::ReceiptInput {
            received_on: None,
            notes: None,
            lines: vec![atlas_procurement::ReceiptLineInput {
                purchase_order_line_id: po.lines[0].id,
                quantity: d("60"),
            }],
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    W {
        tenant,
        company: co.id,
        supplier: sup.id,
        po: po.header.id,
        alice,
        bob,
        carol,
        payable: ids[0],
        grni,
        expense: ids[1],
        bank: ids[2],
    }
}

/// What the API layer does: read the order and receipts through the procurement crate.
async fn facts(pool: &PgPool, w: &W) -> PoFacts {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let po = atlas_procurement::get(&mut tx, w.po).await.unwrap();
    PoFacts {
        purchase_order_id: po.header.id,
        company_id: po.header.company_id,
        supplier_id: po.header.supplier_id,
        currency: po.header.currency.clone(),
        status: po.header.status.clone(),
        lines: po
            .lines
            .iter()
            .map(|l| PoFact {
                line_no: l.line_no,
                product_id: l.product_id,
                ordered: l.quantity,
                received: l.received_quantity / l.uom_factor,
                unit_price: l.unit_price,
                tax_rate: l.tax_rate,
                tax_code_id: None,
                tax_group_id: None,
            })
            .collect(),
    }
}

fn inv_input(
    w: &W,
    number: &str,
    qty: &str,
    price: &str,
    inv_date: &str,
    due: &str,
) -> InvoiceInput {
    InvoiceInput {
        exchange_rate: None,
        purchase_order_id: w.po,
        supplier_invoice_number: number.into(),
        invoice_date: date(inv_date),
        due_date: date(due),
        lines: vec![InvoiceLineInput {
            po_line_no: 1,
            quantity: d(qty),
            unit_price: d(price),
            tax_code_id: None,
            tax_group_id: None,
        }],
    }
}

/// Alice enters a draft invoice (committed); returns its id.
async fn enter(
    pool: &PgPool,
    w: &W,
    number: &str,
    qty: &str,
    price: &str,
    inv_date: &str,
    due: &str,
) -> Result<Uuid, ApiError> {
    let f = facts(pool, w).await;
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let i = create_invoice(
        &mut tx,
        &act(w.alice),
        inv_input(w, number, qty, price, inv_date, due),
        &f,
    )
    .await?;
    tx.commit().await.unwrap();
    Ok(i.header.id)
}

async fn post_inv(
    pool: &PgPool,
    w: &W,
    user: Uuid,
    id: Uuid,
    reason: Option<&str>,
    may: bool,
) -> Result<Invoice, ApiError> {
    let f = facts(pool, w).await;
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let i = post_invoice(&mut tx, &act(user), id, &f, reason, may).await?;
    tx.commit().await.unwrap();
    Ok(i)
}

async fn preview(pool: &PgPool, w: &W, id: Uuid) -> MatchResult {
    let f = facts(pool, w).await;
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    match_invoice(&mut tx, id, &f).await.unwrap()
}

async fn set_tolerance(pool: &PgPool, w: &W, pct: &str) {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    put_tolerance(
        &mut tx,
        &act(w.bob),
        ApSettings {
            match_tolerance_percent: d(pct),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn match_passes_fails_tolerates_and_overrides(pool: PgPool) {
    let w = world(&pool, "A", true).await;
    // 60 received at the ordered price: matches.
    let ok = enter(&pool, &w, "INV-1", "60", "2", "2026-01-10", "2026-02-10")
        .await
        .unwrap();
    assert!(preview(&pool, &w, ok).await.matched);
    // 70 invoiced but only 60 received: fails on quantity, and posting is blocked.
    let bad = enter(&pool, &w, "INV-2", "70", "2", "2026-01-10", "2026-02-10")
        .await
        .unwrap();
    let m = preview(&pool, &w, bad).await;
    assert!(
        !m.matched && m.lines[0].issues[0].contains("exceeds received"),
        "{:?}",
        m.lines[0].issues
    );
    let err = post_inv(&pool, &w, w.bob, bad, None, true)
        .await
        .unwrap_err();
    assert!(
        matches!(&err, ApiError::Conflict(m) if m.contains("match failed")),
        "{err}"
    );
    // A reason without the permission is forbidden; with it, the invoice posts and the override is recorded.
    assert!(matches!(
        post_inv(&pool, &w, w.bob, bad, Some("agreed with supplier"), false)
            .await
            .unwrap_err(),
        ApiError::Forbidden
    ));
    let posted = post_inv(&pool, &w, w.bob, bad, Some("agreed with supplier"), true)
        .await
        .unwrap();
    assert_eq!(posted.header.status, "posted");
    assert_eq!(
        posted.header.match_override_reason.as_deref(),
        Some("agreed with supplier")
    );
    assert_eq!(posted.header.match_overridden_by, Some(w.bob));
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'supplier_invoice.match_overridden'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(n, 1);
    drop(tx);
    // Supplier's own number is unique per supplier.
    assert!(matches!(
        enter(&pool, &w, "INV-1", "1", "2", "2026-01-10", "2026-02-10")
            .await
            .unwrap_err(),
        ApiError::Conflict(_)
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn tolerance_applies_to_quantity(pool: PgPool) {
    let w = world(&pool, "A", true).await;
    let id = enter(&pool, &w, "INV-1", "65", "2", "2026-01-10", "2026-02-10")
        .await
        .unwrap();
    assert!(!preview(&pool, &w, id).await.matched);
    set_tolerance(&pool, &w, "10").await; // 60 x 1.10 = 66
    assert!(preview(&pool, &w, id).await.matched);
    // Price 10% over the order: fails at 5%, passes at 10%.
    let price = enter(&pool, &w, "INV-2", "10", "2.20", "2026-01-10", "2026-02-10")
        .await
        .unwrap();
    set_tolerance(&pool, &w, "5").await;
    assert!(!preview(&pool, &w, price).await.matched);
    set_tolerance(&pool, &w, "10").await;
    assert!(preview(&pool, &w, price).await.matched);
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let err = put_tolerance(
        &mut tx,
        &act(w.bob),
        ApSettings {
            match_tolerance_percent: d("101"),
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(err, ApiError::Validation(_)));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn posting_writes_a_balanced_linked_journal_entry(pool: PgPool) {
    let w = world(&pool, "A", true).await;
    let id = enter(&pool, &w, "INV-1", "60", "2", "2026-01-10", "2026-02-10")
        .await
        .unwrap();
    let i = post_inv(&pool, &w, w.bob, id, None, false).await.unwrap();
    // 60 x 2 = 120, tax 10% = 12, total 132.
    assert_eq!(
        (i.header.subtotal, i.header.tax_total, i.header.total),
        (d("120"), d("12"), d("132"))
    );
    assert_eq!(i.header.number, "SI-2026-000001");
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let e = journal::get(&mut tx, i.header.journal_entry_id.unwrap())
        .await
        .unwrap();
    assert_eq!(e.header.status, "posted");
    assert_eq!(
        (e.header.created_by, e.header.posted_by),
        (w.alice, Some(w.bob))
    );
    let of = |acct: Uuid| {
        e.lines
            .iter()
            .find(|l| l.account_id == acct)
            .map(|l| (l.debit, l.credit))
    };
    assert_eq!(of(w.grni), Some((d("120"), d("0"))));
    assert_eq!(of(w.expense), Some((d("12"), d("0"))));
    assert_eq!(of(w.payable), Some((d("0"), d("132"))));
    let (dr, cr): (Decimal, Decimal) = (
        e.lines.iter().map(|l| l.debit).sum(),
        e.lines.iter().map(|l| l.credit).sum(),
    );
    assert_eq!(dr, cr);
    // Posted invoices are immutable.
    let err = sqlx::query("UPDATE supplier_invoices SET status = 'draft' WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("permission denied") || err.to_string().contains("cannot go"),
        "{err}"
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn entering_user_cannot_post_and_unset_settings_refuse(pool: PgPool) {
    let w = world(&pool, "A", false).await;
    let id = enter(&pool, &w, "INV-1", "60", "2", "2026-01-10", "2026-02-10")
        .await
        .unwrap();
    // Alice entered it: refused even with a mapping.
    let err = post_inv(&pool, &w, w.alice, id, None, false)
        .await
        .unwrap_err();
    assert!(
        matches!(&err, ApiError::Conflict(m) if m.contains("entered")),
        "{err}"
    );
    // Bob is allowed to post, but no accounts are mapped.
    let err = post_inv(&pool, &w, w.bob, id, None, false)
        .await
        .unwrap_err();
    assert!(
        matches!(&err, ApiError::Conflict(m) if m.contains("account settings")),
        "{err}"
    );
    // Mapping a header or wrong-type account is refused.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let err = put_account_settings(
        &mut tx,
        &act(w.bob),
        AccountSettingsInput {
            company_id: w.company,
            payable_account_id: Some(w.expense),
            grni_account_id: None,
            expense_account_id: None,
            bank_account_id: None,
            receivable_account_id: None,
            revenue_account_id: None,
            fx_gain_account_id: None,
            fx_loss_account_id: None,
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(err, ApiError::Validation(_)));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn cancel_reverses_by_linked_entry_and_is_blocked_by_payments(pool: PgPool) {
    let w = world(&pool, "A", true).await;
    let id = enter(&pool, &w, "INV-1", "60", "2", "2026-01-10", "2026-02-10")
        .await
        .unwrap();
    let posted = post_inv(&pool, &w, w.bob, id, None, false).await.unwrap();
    let cancel = |user: Uuid| {
        let pool = pool.clone();
        let (tenant, id) = (w.tenant, id);
        async move {
            let mut tx = begin_tenant(&pool, tenant).await.unwrap();
            let r = cancel_invoice(
                &mut tx,
                &act(user),
                id,
                CancelInput {
                    entry_date: Some(date("2026-01-31")),
                },
            )
            .await;
            if r.is_ok() {
                tx.commit().await.unwrap();
            }
            r
        }
    };
    assert!(
        matches!(cancel(w.bob).await.unwrap_err(), ApiError::Conflict(m) if m.contains("posted"))
    );
    let c = cancel(w.carol).await.unwrap();
    assert_eq!(c.header.status, "cancelled");
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let rev = journal::get(&mut tx, c.header.cancel_entry_id.unwrap())
        .await
        .unwrap();
    assert_eq!(rev.header.reverses_id, posted.header.journal_entry_id);
    assert_eq!(rev.header.status, "posted");
    let tb = trial_balance(
        &mut tx,
        &TrialBalanceParams {
            company_id: w.company,
            from: date("2026-01-01"),
            to: date("2026-01-31"),
        },
    )
    .await
    .unwrap();
    assert!(
        tb.rows.iter().all(|r| r.debit == r.credit),
        "reversal nets every account to zero"
    );
    drop(tx);
    // A second invoice that has a posted payment cannot be cancelled.
    let id2 = enter(&pool, &w, "INV-2", "10", "2", "2026-01-10", "2026-02-10")
        .await
        .unwrap();
    post_inv(&pool, &w, w.bob, id2, None, false).await.unwrap();
    let pay = pay(&pool, &w, &[(id2, "5")], "2026-01-20").await.unwrap();
    post_pay(&pool, &w, w.carol, pay).await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let err = cancel_invoice(
        &mut tx,
        &act(w.carol),
        id2,
        CancelInput {
            entry_date: Some(date("2026-01-31")),
        },
    )
    .await
    .unwrap_err();
    assert!(
        matches!(&err, ApiError::Conflict(m) if m.contains("payments")),
        "{err}"
    );
}

async fn pay(pool: &PgPool, w: &W, allocs: &[(Uuid, &str)], day: &str) -> Result<Uuid, ApiError> {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let p = create_payment(
        &mut tx,
        &act(w.alice),
        PaymentInput {
            supplier_id: w.supplier,
            payment_date: date(day),
            reference: Some("BANK-1".into()),
            allocations: allocs
                .iter()
                .map(|(i, a)| AllocationInput {
                    invoice_id: *i,
                    amount: d(a),
                })
                .collect(),
        },
    )
    .await?;
    tx.commit().await.unwrap();
    Ok(p.header.id)
}

async fn post_pay(pool: &PgPool, w: &W, user: Uuid, id: Uuid) -> Result<Payment, ApiError> {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let p = post_payment(&mut tx, &act(user), id).await?;
    tx.commit().await.unwrap();
    Ok(p)
}

async fn open_of(pool: &PgPool, w: &W, id: Uuid) -> Decimal {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    get_invoice(&mut tx, id).await.unwrap().header.open
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn payments_partial_then_full_with_journal_and_statement(pool: PgPool) {
    let w = world(&pool, "A", true).await;
    let id = enter(&pool, &w, "INV-1", "60", "2", "2026-01-10", "2026-02-10")
        .await
        .unwrap(); // total 132
                   // Only posted invoices are paid.
    assert!(matches!(
        pay(&pool, &w, &[(id, "10")], "2026-01-20")
            .await
            .unwrap_err(),
        ApiError::Conflict(_)
    ));
    post_inv(&pool, &w, w.bob, id, None, false).await.unwrap();
    assert_eq!(open_of(&pool, &w, id).await, d("132"));
    let p1 = pay(&pool, &w, &[(id, "50")], "2026-01-20").await.unwrap();
    // The entering user cannot post it; another user can.
    assert!(matches!(
        post_pay(&pool, &w, w.alice, p1).await.unwrap_err(),
        ApiError::Conflict(_)
    ));
    let posted = post_pay(&pool, &w, w.bob, p1).await.unwrap();
    assert_eq!(posted.header.number, "PAY-2026-000001");
    assert_eq!(open_of(&pool, &w, id).await, d("82"));
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let e = journal::get(&mut tx, posted.header.journal_entry_id.unwrap())
        .await
        .unwrap();
    let of = |acct: Uuid| {
        e.lines
            .iter()
            .find(|l| l.account_id == acct)
            .map(|l| (l.debit, l.credit))
    };
    assert_eq!(
        (of(w.payable), of(w.bank)),
        (Some((d("50"), d("0"))), Some((d("0"), d("50"))))
    );
    drop(tx);
    // More than what is open is refused; the rest pays it off.
    assert!(matches!(
        pay(&pool, &w, &[(id, "82.01")], "2026-01-25")
            .await
            .unwrap_err(),
        ApiError::Conflict(_)
    ));
    let p2 = pay(&pool, &w, &[(id, "82")], "2026-01-25").await.unwrap();
    post_pay(&pool, &w, w.bob, p2).await.unwrap();
    assert_eq!(open_of(&pool, &w, id).await, d("0"));
    assert!(matches!(
        pay(&pool, &w, &[(id, "1")], "2026-01-26")
            .await
            .unwrap_err(),
        ApiError::Conflict(_)
    ));
    // Statement: invoice then two payments, back to zero.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let st = statement(
        &mut tx,
        w.supplier,
        &StatementParams {
            company_id: w.company,
            currency: "EUR".into(),
            from: date("2026-01-01"),
            to: date("2026-01-31"),
        },
    )
    .await
    .unwrap();
    let rows: Vec<(&str, Decimal)> = st
        .lines
        .iter()
        .map(|l| (l.kind.as_str(), l.balance))
        .collect();
    assert_eq!(
        rows,
        vec![
            ("invoice", d("132")),
            ("payment", d("82")),
            ("payment", d("0"))
        ]
    );
    let st = statement(
        &mut tx,
        w.supplier,
        &StatementParams {
            company_id: w.company,
            currency: "EUR".into(),
            from: date("2026-01-22"),
            to: date("2026-01-31"),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (st.opening_balance, st.lines.len(), st.closing_balance),
        (d("82"), 1, d("0"))
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn due_and_overdue_invoices_notify_payment_holders_once_each(pool: PgPool) {
    let w = world(&pool, "A", true).await;
    // Carol may pay; Alice may not.
    let role: Uuid =
        sqlx::query_scalar("INSERT INTO roles (tenant_id, name) VALUES ($1, 'payer') RETURNING id")
            .bind(w.tenant)
            .fetch_one(&pool)
            .await
            .unwrap();
    sqlx::query("INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, 'payment.write')")
        .bind(w.tenant)
        .bind(role)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES ($1, $2, $3)")
        .bind(w.tenant)
        .bind(w.carol)
        .bind(role)
        .execute(&pool)
        .await
        .unwrap();
    // 22.00 each: one due in 2 days, one 5 days past due, one far in the future.
    for (n, due) in [
        ("SOON", "2026-03-17"),
        ("LATE", "2026-03-10"),
        ("LATER", "2026-04-30"),
    ] {
        let id = enter(&pool, &w, n, "10", "2", "2026-01-05", due)
            .await
            .unwrap();
        post_inv(&pool, &w, w.bob, id, None, false).await.unwrap();
    }
    let sweep = |day: &'static str| {
        let pool = pool.clone();
        let tenant = w.tenant;
        async move {
            let mut tx = begin_tenant(&pool, tenant).await.unwrap();
            let n = notify_due(&mut tx, date(day)).await.unwrap();
            tx.commit().await.unwrap();
            n
        }
    };
    assert_eq!(
        sweep("2026-03-15").await,
        2,
        "soon and late, not the far one"
    );
    assert_eq!(
        sweep("2026-03-15").await,
        0,
        "running again repeats nothing"
    );
    let kinds: Vec<String> =
        sqlx::query_scalar("SELECT kind FROM notifications WHERE user_id = $1 ORDER BY kind")
            .bind(w.carol)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(kinds, ["invoice_due", "invoice_overdue"]);
    let alice: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE user_id = $1 AND kind LIKE 'invoice%'",
    )
    .bind(w.alice)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(alice, 0);
    // Two days on, the "soon" invoice is overdue: a different kind, so it is told once more.
    assert_eq!(sweep("2026-03-18").await, 1);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn aging_buckets_by_due_date(pool: PgPool) {
    let w = world(&pool, "A", true).await;
    // Ten of 2.00 plus 10% tax = 22.00 each; due dates relative to 2026-03-15.
    let cases = [
        ("A", "2026-03-20", "current"),
        ("B", "2026-03-15", "current"),
        ("C", "2026-03-01", "1-30"),
        ("D", "2026-02-12", "31-60"),
        ("E", "2026-01-10", "61+"),
    ];
    for (n, due, _) in cases {
        let id = enter(&pool, &w, n, "10", "2", "2026-01-05", due)
            .await
            .unwrap();
        post_inv(&pool, &w, w.bob, id, None, false).await.unwrap();
    }
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = aging(
        &mut tx,
        &AgingParams {
            company_id: w.company,
            as_of: Some(date("2026-03-15")),
        },
    )
    .await
    .unwrap();
    for (n, _, bucket) in cases {
        let it = r
            .items
            .iter()
            .find(|i| i.supplier_invoice_number == n)
            .unwrap();
        assert_eq!(it.bucket, bucket, "{n}");
    }
    assert_eq!(r.rows.len(), 1);
    let row = &r.rows[0];
    assert_eq!(
        (
            row.current,
            row.days_1_30,
            row.days_31_60,
            row.days_61_plus,
            row.total
        ),
        (d("44"), d("22"), d("22"), d("22"), d("110"))
    );
    assert_eq!(
        (
            bucket(0),
            bucket(1),
            bucket(30),
            bucket(31),
            bucket(60),
            bucket(61)
        ),
        ("current", "1-30", "1-30", "31-60", "31-60", "61+")
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn tenants_cannot_see_each_others_payables(pool: PgPool) {
    let (a, b) = (world(&pool, "A", true).await, world(&pool, "B", true).await);
    let id = enter(&pool, &a, "INV-1", "60", "2", "2026-01-10", "2026-02-10")
        .await
        .unwrap();
    post_inv(&pool, &a, a.bob, id, None, false).await.unwrap();
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert_eq!(
        list_invoices(&mut tx, &InvoiceListParams::default())
            .await
            .unwrap()
            .total,
        0
    );
    assert!(matches!(
        get_invoice(&mut tx, id).await.unwrap_err(),
        ApiError::NotFound(_)
    ));
    assert!(aging(
        &mut tx,
        &AgingParams {
            company_id: a.company,
            as_of: None
        }
    )
    .await
    .unwrap()
    .items
    .is_empty());
    assert!(get_account_settings(&mut tx, a.company)
        .await
        .unwrap()
        .payable_account_id
        .is_none());
    // Tenant B's own invoice may reuse the supplier's number: uniqueness is per supplier, and suppliers are per tenant.
    drop(tx);
    enter(&pool, &b, "INV-1", "60", "2", "2026-01-10", "2026-02-10")
        .await
        .unwrap();
}

/// With an active workflow (ADR 0019) posting waits for its approval; with none, the other tests show it is unchanged.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn posting_waits_for_the_workflow_approval(pool: PgPool) {
    let w = world(&pool, "WF", true).await;
    let role: Uuid = sqlx::query_scalar(
        "INSERT INTO roles (tenant_id, name) VALUES ($1, 'ap-approver') RETURNING id",
    )
    .bind(w.tenant)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, 'supplier_invoice.post')")
        .bind(w.tenant)
        .bind(role)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES ($1, $2, $3)")
        .bind(w.tenant)
        .bind(w.carol)
        .bind(role)
        .execute(&pool)
        .await
        .unwrap();
    let step = atlas_workflow::WorkflowStepInput {
        name: None,
        min_amount: None,
        currency: None,
        company_id: None,
        warehouse_id: None,
        approver_kind: "role".into(),
        role_id: Some(role),
        user_id: None,
        mode: None,
    };
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    atlas_workflow::publish(
        &mut tx,
        &act(w.bob),
        "supplier_invoice",
        atlas_workflow::DefinitionInput { steps: vec![step] },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let id = enter(&pool, &w, "INV-WF", "60", "2", "2026-01-10", "2026-02-10")
        .await
        .unwrap();
    let err = post_inv(&pool, &w, w.bob, id, None, false)
        .await
        .unwrap_err();
    assert!(
        matches!(&err, ApiError::Conflict(m) if m.contains("workflow")),
        "{err}"
    );
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let doc = atlas_finance::ap::workflow_doc(&mut tx, id).await.unwrap();
    assert!(
        atlas_workflow::decide(&mut tx, &act(w.alice), &doc, true, None)
            .await
            .is_err(),
        "the enterer never approves"
    );
    atlas_workflow::decide(&mut tx, &act(w.carol), &doc, true, Some("matches the PO"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        post_inv(&pool, &w, w.bob, id, None, false)
            .await
            .unwrap()
            .header
            .status,
        "posted"
    );
}

/// An invoice posted before its workflow was published has no instance: its timeline must be empty, not "not started".
#[sqlx::test(migrations = "../../../database/migrations")]
async fn an_invoice_posted_before_the_workflow_has_no_not_started_timeline(pool: PgPool) {
    let w = world(&pool, "A", true).await;
    let id = enter(&pool, &w, "INV-OLD", "60", "2", "2026-01-10", "2026-02-10")
        .await
        .unwrap();
    assert_eq!(
        post_inv(&pool, &w, w.bob, id, None, false)
            .await
            .unwrap()
            .header
            .status,
        "posted"
    );
    let role: Uuid = sqlx::query_scalar(
        "INSERT INTO roles (tenant_id, name) VALUES ($1, 'late-approver') RETURNING id",
    )
    .bind(w.tenant)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, 'supplier_invoice.post')")
        .bind(w.tenant)
        .bind(role)
        .execute(&pool)
        .await
        .unwrap();
    let step = atlas_workflow::WorkflowStepInput {
        name: None,
        min_amount: None,
        currency: None,
        company_id: None,
        warehouse_id: None,
        approver_kind: "role".into(),
        role_id: Some(role),
        user_id: None,
        mode: None,
    };
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    atlas_workflow::publish(
        &mut tx,
        &act(w.bob),
        "supplier_invoice",
        atlas_workflow::DefinitionInput { steps: vec![step] },
    )
    .await
    .unwrap();
    let doc = atlas_finance::ap::workflow_doc(&mut tx, id).await.unwrap();
    assert!(!doc.open);
    assert!(atlas_workflow::timeline(&mut tx, &doc, w.bob, true)
        .await
        .unwrap()
        .is_none());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn supplier_invoice_tax_code_debits_input_tax_and_cancel_mirrors(pool: PgPool) {
    let w = world(&pool, "A", true).await;
    // An input code of 10% posting to an asset account (the test reuses the bank account as the tax receivable).
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let a = act(w.alice);
    let code = atlas_tax::create_code(
        &mut tx,
        &a,
        atlas_tax::TaxCodeInput {
            code: "PIN".into(),
            name: "Input 10".into(),
            rate: d("10"),
            kind: "input".into(),
            price_inclusive: false,
            valid_from: None,
            valid_to: None,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let f = facts(&pool, &w).await;
    let mut input = inv_input(&w, "INV-T", "60", "2", "2026-01-10", "2026-02-10");
    input.lines[0].tax_code_id = Some(code.id);
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let i = create_invoice(&mut tx, &a, input, &f).await.unwrap();
    tx.commit().await.unwrap();
    // The code replaces the order line's ad-hoc 10%: 60 x 2 = 120, tax 12, total 132.
    assert_eq!(
        (i.header.subtotal, i.header.tax_total, i.header.total),
        (d("120"), d("12"), d("132"))
    );
    assert_eq!(i.taxes.len(), 1);
    // Before the account is mapped, posting is refused.
    let err = post_inv(&pool, &w, w.bob, i.header.id, None, false)
        .await
        .unwrap_err();
    assert!(
        matches!(err, ApiError::Conflict(ref m) if m.contains("PIN")),
        "{err:?}"
    );
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    atlas_tax::set_code_account(
        &mut tx,
        &a,
        code.id,
        atlas_tax::TaxCodeAccountInput {
            company_id: w.company,
            account_id: w.bank,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let p = post_inv(&pool, &w, w.bob, i.header.id, None, false)
        .await
        .unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let e = journal::get(&mut tx, p.header.journal_entry_id.unwrap())
        .await
        .unwrap();
    let of = |acct: Uuid| {
        e.lines
            .iter()
            .find(|l| l.account_id == acct)
            .map(|l| (l.debit, l.credit))
    };
    // GRNI 120, input tax 12, payable 132; nothing left for expense.
    assert_eq!(of(w.grni), Some((d("120"), d("0"))));
    assert_eq!(of(w.bank), Some((d("12"), d("0"))));
    assert_eq!(of(w.payable), Some((d("0"), d("132"))));
    assert_eq!(of(w.expense), None);
    let s = atlas_tax::report::summary(
        &mut tx,
        &atlas_tax::report::ReportParams {
            from: Some(date("2026-01-01")),
            to: Some(date("2026-01-31")),
            company_id: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (s.input_tax, s.output_tax, s.net_payable),
        (d("12"), d("0"), d("-12"))
    );
    drop(tx);
    // Cancelling reverses the whole entry, so the input tax line is mirrored.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let c = cancel_invoice(
        &mut tx,
        &act(w.carol),
        i.header.id,
        CancelInput {
            entry_date: Some(date("2026-03-05")),
        },
    )
    .await
    .unwrap();
    let r = journal::get(&mut tx, c.header.cancel_entry_id.unwrap())
        .await
        .unwrap();
    let rl = r.lines.iter().find(|l| l.account_id == w.bank).unwrap();
    assert_eq!((rl.debit, rl.credit), (d("0"), d("12")));
}

/// ADR 0030: a USD order and invoice for a GBP company post in GBP; goods received clear GRNI at the ORDER's rate, the rest at the invoice's.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_foreign_currency_supplier_invoice_posts_in_the_base_currency(pool: PgPool) {
    let w = world(&pool, "A", true).await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    atlas_currency::set_base_currency(&mut tx, &act(w.alice), w.company, "GBP")
        .await
        .unwrap();
    let wh: Uuid = sqlx::query_scalar("SELECT id FROM warehouses LIMIT 1")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let product: Uuid = sqlx::query_scalar("SELECT id FROM products LIMIT 1")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    // 100 x 2.00 USD, ad-hoc tax 10%, ordered at 0.85 GBP per USD.
    let po = atlas_procurement::create(
        &mut tx,
        &act(w.alice),
        atlas_procurement::PurchaseOrderInput {
            order_date: None,
            exchange_rate: Some(d("0.85")),
            supplier_id: w.supplier,
            warehouse_id: wh,
            currency: Some("USD".into()),
            expected_date: None,
            notes: None,
            extensions: None,
            lines: vec![atlas_procurement::NewLine {
                product_id: product,
                quantity: d("100"),
                unit_price: d("2"),
                tax_rate: Some(d("10")),
                unit_id: None,
                extensions: None,
                tax_code_id: None,
                tax_group_id: None,
            }],
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (po.header.exchange_rate, po.header.base_currency.as_str()),
        (d("0.85"), "GBP")
    );
    assert_eq!(po.base_total, d("220.00") * d("0.85")); // (200 + 20 tax) * 0.85 = 187.00
    atlas_procurement::approve(&mut tx, &act(w.bob), po.header.id)
        .await
        .unwrap();
    atlas_procurement::receive(
        &mut tx,
        &act(w.alice),
        po.header.id,
        "key-fx",
        atlas_procurement::ReceiptInput {
            received_on: None,
            notes: None,
            lines: vec![atlas_procurement::ReceiptLineInput {
                purchase_order_line_id: po.lines[0].id,
                quantity: d("60"),
            }],
        },
    )
    .await
    .unwrap();
    // Stock was valued in the base currency: this receipt 60 x 2.00 x 0.85 = 102.00, plus the 120.00 of the fixture's own receipt.
    let value: Decimal = sqlx::query_scalar(
        "SELECT COALESCE(sum(value), 0) FROM stock_movements WHERE source_type = 'goods_receipt'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(value, d("222.00"));
    let po = atlas_procurement::get(&mut tx, po.header.id).await.unwrap();
    let f = PoFacts {
        purchase_order_id: po.header.id,
        company_id: po.header.company_id,
        supplier_id: po.header.supplier_id,
        currency: po.header.currency.clone(),
        status: po.header.status.clone(),
        lines: po
            .lines
            .iter()
            .map(|l| PoFact {
                line_no: l.line_no,
                product_id: l.product_id,
                ordered: l.quantity,
                received: l.received_quantity / l.uom_factor,
                unit_price: l.unit_price,
                tax_rate: l.tax_rate,
                tax_code_id: None,
                tax_group_id: None,
            })
            .collect(),
    };
    // The invoice is entered at 0.90 (the supplier's day): 60 x 2.00 + 10% = 132.00 USD = 118.80 GBP.
    let mut inp = inv_input(&w, "FX-1", "60", "2", "2026-01-10", "2026-02-10");
    inp.purchase_order_id = po.header.id;
    inp.exchange_rate = Some(d("0.90"));
    let inv = create_invoice(&mut tx, &act(w.alice), inp, &f)
        .await
        .unwrap();
    assert_eq!(
        (
            inv.header.total,
            inv.header.base_total,
            inv.header.base_currency.as_str()
        ),
        (d("132"), d("118.80"), "GBP")
    );
    let posted = post_invoice(&mut tx, &act(w.bob), inv.header.id, &f, None, false)
        .await
        .unwrap();
    let e = journal::get(&mut tx, posted.header.journal_entry_id.unwrap())
        .await
        .unwrap();
    assert_eq!(e.header.currency, "GBP");
    let of = |acct: Uuid| {
        e.lines
            .iter()
            .find(|l| l.account_id == acct)
            .map(|l| (l.debit, l.credit))
    };
    // GRNI clears at the order's rate (120 x 0.85); the payable is the invoice's (132 x 0.90); expense takes the rest,
    // including the 6.00 GBP difference between the two rates (no exchange difference is recognised, ADR 0030).
    assert_eq!(of(w.grni), Some((d("102.00"), d("0"))));
    assert_eq!(of(w.payable), Some((d("0"), d("118.80"))));
    assert_eq!(of(w.expense), Some((d("16.80"), d("0"))));
    let (dr, cr): (Decimal, Decimal) = (
        e.lines.iter().map(|l| l.debit).sum(),
        e.lines.iter().map(|l| l.credit).sum(),
    );
    assert_eq!(dr, cr);
    // Paying it (ADR 0033): 10.00 USD booked at 0.90 = 9.00 GBP, paid at 0.95 = 9.50 GBP, an exchange loss of 0.50.
    let pay = create_payment(
        &mut tx,
        &act(w.alice),
        PaymentInput {
            supplier_id: w.supplier,
            payment_date: date("2026-01-20"),
            reference: None,
            allocations: vec![AllocationInput {
                invoice_id: inv.header.id,
                amount: d("10"),
            }],
        },
    )
    .await
    .unwrap();
    atlas_currency::add_rate(
        &mut tx,
        &act(w.alice),
        atlas_currency::RateInput {
            from_currency: "USD".into(),
            to_currency: "GBP".into(),
            rate: d("0.95"),
            rate_date: date("2026-01-20"),
        },
        date("2026-12-13"),
    )
    .await
    .unwrap();
    // Without the gain and loss accounts posting is refused.
    let err = post_payment(&mut tx, &act(w.bob), pay.header.id)
        .await
        .unwrap_err();
    assert!(
        matches!(&err, ApiError::Conflict(m) if m.contains("exchange gain")),
        "{err}"
    );
    let ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM accounts WHERE code IN ('4100', '5200') ORDER BY code")
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    let cur = get_account_settings(&mut tx, w.company).await.unwrap();
    put_account_settings(
        &mut tx,
        &act(w.alice),
        AccountSettingsInput {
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
    let paid = post_payment(&mut tx, &act(w.bob), pay.header.id)
        .await
        .unwrap();
    let e = journal::get(&mut tx, paid.header.journal_entry_id.unwrap())
        .await
        .unwrap();
    assert_eq!(e.header.currency, "GBP");
    let of = |acct: Uuid| {
        e.lines
            .iter()
            .find(|l| l.account_id == acct)
            .map(|l| (l.debit, l.credit))
    };
    assert_eq!(of(w.payable), Some((d("9.00"), d("0"))));
    assert_eq!(of(ids[1]), Some((d("0.50"), d("0"))));
    assert_eq!(e.lines.len(), 3);
    let (dr, cr): (Decimal, Decimal) = (
        e.lines.iter().map(|l| l.debit).sum(),
        e.lines.iter().map(|l| l.credit).sum(),
    );
    assert_eq!((dr, cr), (d("9.50"), d("9.50")));
}
