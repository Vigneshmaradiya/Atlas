//! Stock valuation and the posting engine (ADR 0018): moving-average math, GRNI and COGS journals, reversal, opt-out, the
//! AP match clearing GRNI, transfers carrying cost, isolation. The API layer calls `post_event` after the domain call in
//! one transaction; the tests do the same.
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_finance::stock_posting::*;
use atlas_finance::*;
use atlas_inventory::{post, post_valued, Cost, Posting};
use atlas_sales::deliveries::{self, DeliveryInput, DeliveryLineInput};
use atlas_sales::orders::{self, ConfirmInput, OrderInput};
use atlas_sales::SalesLineInput;
use chrono::{Datelike, Utc};
use rust_decimal::Decimal;
use sqlx::PgPool;
use std::str::FromStr;
use uuid::Uuid;

struct W {
    tenant: Uuid,
    company: Uuid,
    alice: Uuid,
    bob: Uuid,
    supplier: Uuid,
    customer: Uuid,
    product: Uuid,
    wh: Uuid,
    inventory: Uuid,
    cogs: Uuid,
    grni: Uuid,
    expense: Uuid,
    payable: Uuid,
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

/// Tenant, two users, starter chart plus a GRNI account, a period covering today, finance settings with GRNI mapped, one
/// warehouse, product, supplier and customer. No posting rules yet.
async fn world(pool: &PgPool, name: &str) -> W {
    let tenant: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap();
    let mut u = Vec::new();
    for s in ["alice", "bob"] {
        u.push(
            sqlx::query_scalar::<_, Uuid>("INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', $2) RETURNING id")
                .bind(tenant)
                .bind(format!("{name}-{s}"))
                .fetch_one(pool)
                .await
                .unwrap(),
        );
    }
    let (alice, bob) = (u[0], u[1]);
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
    let year = Utc::now().year();
    create_period(
        &mut tx,
        &a,
        PeriodInput {
            company_id: co.id,
            name: "this year".into(),
            start_date: format!("{year}-01-01").parse().unwrap(),
            end_date: format!("{year}-12-31").parse().unwrap(),
        },
    )
    .await
    .unwrap();
    let mut ids = Vec::new();
    for code in ["1300", "5100", "5200", "2100", "1100"] {
        ids.push(
            sqlx::query_scalar::<_, Uuid>("SELECT id FROM accounts WHERE code = $1")
                .bind(code)
                .fetch_one(&mut *tx)
                .await
                .unwrap(),
        );
    }
    atlas_finance::ap::put_account_settings(
        &mut tx,
        &a,
        atlas_finance::ap::AccountSettingsInput {
            company_id: co.id,
            payable_account_id: Some(ids[3]),
            grni_account_id: Some(grni),
            expense_account_id: Some(ids[2]),
            bank_account_id: Some(ids[4]),
            receivable_account_id: None,
            revenue_account_id: None,
            fx_gain_account_id: None,
            fx_loss_account_id: None,
        },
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
    tx.commit().await.unwrap();
    W {
        tenant,
        company: co.id,
        alice,
        bob,
        supplier: sup.id,
        customer: cu.id,
        product: p1.id,
        wh: wh.id,
        inventory: ids[0],
        cogs: ids[1],
        expense: ids[2],
        payable: ids[3],
        grni,
    }
}

async fn set_rules(pool: &PgPool, w: &W, kinds: &[&str]) -> Result<(), ApiError> {
    let rule = |k: &str| match k {
        "goods_receipt" => (w.inventory, w.grni),
        "goods_issue_sale" => (w.cogs, w.inventory),
        "production_receipt" => (w.inventory, w.inventory),
        _ => (w.inventory, w.cogs),
    };
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    put_rules(
        &mut tx,
        &act(w.alice),
        RulesInput {
            company_id: w.company,
            currency: "EUR".into(),
            rules: kinds
                .iter()
                .map(|k| RuleInput {
                    event_kind: (*k).into(),
                    debit_account_id: rule(k).0,
                    credit_account_id: rule(k).1,
                })
                .collect(),
        },
    )
    .await?;
    tx.commit().await.unwrap();
    Ok(())
}

/// A purchase order of `qty` at `price` (no tax), fully received; the engine runs like the API handler does.
async fn receive(pool: &PgPool, w: &W, qty: &str, price: &str) -> (Uuid, Uuid) {
    let a = act(w.alice);
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let po = atlas_procurement::create(
        &mut tx,
        &a,
        atlas_procurement::PurchaseOrderInput {
            order_date: None,
            exchange_rate: None,
            supplier_id: w.supplier,
            warehouse_id: w.wh,
            currency: Some("EUR".into()),
            expected_date: None,
            notes: None,
            extensions: None,
            lines: vec![atlas_procurement::NewLine {
                product_id: w.product,
                quantity: d(qty),
                unit_price: d(price),
                tax_rate: None,
                unit_id: None,
                extensions: None,
                tax_code_id: None,
                tax_group_id: None,
            }],
        },
    )
    .await
    .unwrap();
    atlas_procurement::approve(&mut tx, &act(w.bob), po.header.id)
        .await
        .unwrap();
    let key = Uuid::new_v4().to_string();
    let out = atlas_procurement::receive(
        &mut tx,
        &a,
        po.header.id,
        &key,
        atlas_procurement::ReceiptInput {
            received_on: None,
            notes: None,
            lines: vec![atlas_procurement::ReceiptLineInput {
                purchase_order_line_id: po.lines[0].id,
                quantity: d(qty),
            }],
        },
    )
    .await
    .unwrap();
    let atlas_procurement::Received::Created(r) = out else {
        panic!("replayed")
    };
    post_event(&mut tx, &a, Event::GoodsReceipt, r.header.id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    (po.header.id, r.header.id)
}

async fn reverse_receipt(pool: &PgPool, w: &W, receipt: Uuid) -> Result<(), ApiError> {
    let a = act(w.alice);
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    atlas_procurement::reverse(
        &mut tx,
        &a,
        receipt,
        &Uuid::new_v4().to_string(),
        "wrong goods",
    )
    .await?;
    post_event(&mut tx, &a, Event::GoodsReceiptReversal, receipt).await?;
    tx.commit().await.unwrap();
    Ok(())
}

/// Delivers `qty` on a new order at price 9 and returns the delivery id.
async fn deliver(pool: &PgPool, w: &W, qty: &str) -> Uuid {
    let a = act(w.alice);
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let o = orders::create(
        &mut tx,
        &a,
        OrderInput {
            order_date: None,
            exchange_rate: None,
            customer_id: w.customer,
            warehouse_id: w.wh,
            currency: Some("EUR".into()),
            delivery_date: None,
            notes: None,
            reserve_stock: Some(false),
            lines: vec![SalesLineInput {
                product_id: w.product,
                quantity: d(qty),
                unit_price: d("9"),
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
    let dl = deliveries::create(
        &mut tx,
        &a,
        o.header.id,
        DeliveryInput {
            delivered_on: None,
            notes: None,
            lines: vec![DeliveryLineInput {
                sales_order_line_id: o.lines[0].id,
                quantity: d(qty),
            }],
        },
    )
    .await
    .unwrap();
    post_event(&mut tx, &a, Event::Delivery, dl.header.id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    dl.header.id
}

async fn balance(pool: &PgPool, w: &W) -> (Decimal, Decimal) {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    sqlx::query_as(
        "SELECT quantity, value FROM stock_balances WHERE product_id = $1 AND warehouse_id = $2",
    )
    .bind(w.product)
    .bind(w.wh)
    .fetch_one(&mut *tx)
    .await
    .unwrap()
}

async fn journals(pool: &PgPool, w: &W, source: &str, id: Uuid) -> Vec<DocumentJournal> {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    document_journals(&mut tx, source, id).await.unwrap()
}

/// (debit, credit) lines of an entry as (account, amount) plus its flags.
async fn lines(pool: &PgPool, w: &W, entry: Uuid) -> (Vec<(Uuid, Decimal)>, Vec<(Uuid, Decimal)>) {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let e = atlas_finance::journal::get(&mut tx, entry).await.unwrap();
    assert_eq!(e.header.status, "posted");
    let dr: Vec<_> = e
        .lines
        .iter()
        .filter(|l| l.debit > Decimal::ZERO)
        .map(|l| (l.account_id, l.debit))
        .collect();
    let cr: Vec<_> = e
        .lines
        .iter()
        .filter(|l| l.credit > Decimal::ZERO)
        .map(|l| (l.account_id, l.credit))
        .collect();
    assert_eq!(
        dr.iter().map(|x| x.1).sum::<Decimal>(),
        cr.iter().map(|x| x.1).sum::<Decimal>(),
        "balanced"
    );
    (dr, cr)
}

async fn ledger(pool: &PgPool, w: &W, account: Uuid) -> Decimal {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    sqlx::query_scalar(
        "SELECT COALESCE(sum(l.debit) - sum(l.credit), 0) FROM journal_lines l JOIN journal_entries e ON e.id = l.entry_id AND e.status = 'posted' WHERE l.account_id = $1",
    )
    .bind(account)
    .fetch_one(&mut *tx)
    .await
    .unwrap()
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn average_cost_follows_receipts_and_issues(pool: PgPool) {
    let w = world(&pool, "A").await;
    // No rules: posting is off, stock is still valued.
    let (_, r1) = receive(&pool, &w, "10", "2").await;
    assert_eq!(balance(&pool, &w).await, (d("10"), d("20")));
    assert!(journals(&pool, &w, "goods_receipt", r1).await.is_empty());
    receive(&pool, &w, "10", "4").await;
    assert_eq!(balance(&pool, &w).await, (d("20"), d("60")), "average 3.00");
    // Issue 5 at the average: 15.00 leaves.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    post(
        &mut tx,
        &Posting {
            product_id: w.product,
            warehouse_id: w.wh,
            quantity: d("-5"),
            movement_type: "issue",
            source_type: "t",
            source_id: Uuid::new_v4(),
            created_by: w.alice,
        },
    )
    .await
    .unwrap();
    // Opening stock with its own unit cost joins the average.
    post_valued(
        &mut tx,
        &Posting {
            product_id: w.product,
            warehouse_id: w.wh,
            quantity: d("5"),
            movement_type: "opening",
            source_type: "t",
            source_id: Uuid::new_v4(),
            created_by: w.alice,
        },
        None,
        Cost::Unit(d("9")),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(balance(&pool, &w).await, (d("20"), d("90")), "45 + 45");
    // Emptying the balance takes every cent, so no residue stays.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    post(
        &mut tx,
        &Posting {
            product_id: w.product,
            warehouse_id: w.wh,
            quantity: d("-7"),
            movement_type: "issue",
            source_type: "t",
            source_id: Uuid::new_v4(),
            created_by: w.alice,
        },
    )
    .await
    .unwrap();
    post(
        &mut tx,
        &Posting {
            product_id: w.product,
            warehouse_id: w.wh,
            quantity: d("-13"),
            movement_type: "issue",
            source_type: "t",
            source_id: Uuid::new_v4(),
            created_by: w.alice,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(balance(&pool, &w).await, (d("0"), d("0")));
    // Movement values add up to the balance value (append-only ledger).
    let sum: Decimal = sqlx::query_scalar("SELECT COALESCE(sum(value), 0) FROM stock_movements")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(sum, d("0"));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn receipt_and_delivery_post_balanced_journals_and_reverse(pool: PgPool) {
    let w = world(&pool, "A").await;
    set_rules(&pool, &w, &["goods_receipt", "goods_issue_sale"])
        .await
        .unwrap();
    let (_, r1) = receive(&pool, &w, "10", "2").await;
    let j = journals(&pool, &w, "goods_receipt", r1).await;
    assert_eq!(j.len(), 1);
    assert_eq!(j[0].total, d("20"));
    let (dr, cr) = lines(&pool, &w, j[0].journal_entry_id).await;
    assert_eq!(
        (dr, cr),
        (vec![(w.inventory, d("20"))], vec![(w.grni, d("20"))])
    );
    // The entry was written and posted by the person who moved the stock, flagged as system generated.
    let (by, at, flag): (Uuid, Uuid, bool) = sqlx::query_as(
        "SELECT created_by, posted_by, system_generated FROM journal_entries WHERE id = $1",
    )
    .bind(j[0].journal_entry_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((by, at, flag), (w.alice, w.alice, true));
    receive(&pool, &w, "10", "4").await;

    // Delivery of 5 at the average of 3.00: cost of goods 15.00.
    let dl = deliver(&pool, &w, "5").await;
    let j = journals(&pool, &w, "delivery", dl).await;
    assert_eq!(j.len(), 1);
    let (dr, cr) = lines(&pool, &w, j[0].journal_entry_id).await;
    assert_eq!(
        (dr, cr),
        (vec![(w.cogs, d("15"))], vec![(w.inventory, d("15"))])
    );
    assert_eq!(balance(&pool, &w).await, (d("15"), d("45")));

    // Reversing the delivery restores stock at the issued cost and posts the linked mirror entry.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    deliveries::reverse(&mut tx, &act(w.alice), dl, "returned")
        .await
        .unwrap();
    post_event(&mut tx, &act(w.alice), Event::DeliveryReversal, dl)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(balance(&pool, &w).await, (d("20"), d("60")));
    let j = journals(&pool, &w, "delivery", dl).await;
    assert_eq!(
        j.iter().map(|x| x.direction.as_str()).collect::<Vec<_>>(),
        ["posting", "reversal"]
    );
    let rev = j.iter().find(|x| x.direction == "reversal").unwrap();
    let (dr, cr) = lines(&pool, &w, rev.journal_entry_id).await;
    assert_eq!(
        (dr, cr),
        (vec![(w.inventory, d("15"))], vec![(w.cogs, d("15"))])
    );
    let reverses: Option<Uuid> =
        sqlx::query_scalar("SELECT reverses_id FROM journal_entries WHERE id = $1")
            .bind(rev.journal_entry_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(reverses.is_some());
    assert_eq!(ledger(&pool, &w, w.cogs).await, d("0"));

    // A person cannot reverse a generated entry by hand.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let hand = atlas_finance::journal::reverse(
        &mut tx,
        &act(w.bob),
        j[0].journal_entry_id,
        atlas_finance::journal::ReverseInput { entry_date: None },
    )
    .await;
    assert!(matches!(hand, Err(ApiError::Conflict(_))));
    drop(tx);

    // Reversing the first receipt takes its stock out at ITS cost (20.00), not the average, and mirrors its entry.
    reverse_receipt(&pool, &w, r1).await.unwrap();
    assert_eq!(balance(&pool, &w).await, (d("10"), d("40")));
    assert_eq!(journals(&pool, &w, "goods_receipt", r1).await.len(), 2);
    assert_eq!(ledger(&pool, &w, w.grni).await, d("-40"));
    // Stock value and the inventory account agree: the report reconciles to zero.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let rep = valuation_report(&mut tx, &ValuationParams::default())
        .await
        .unwrap();
    assert_eq!(rep.total_value, d("40"));
    assert_eq!(rep.rows[0].average_cost, d("4"));
    assert_eq!(rep.reconciliation.len(), 1);
    assert_eq!(rep.reconciliation[0].ledger_balance, d("40"));
    assert_eq!(rep.reconciliation[0].difference, d("0"));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn without_a_rule_for_the_event_nothing_posts(pool: PgPool) {
    let w = world(&pool, "A").await;
    // Only receipts are configured: the delivery stays unposted and does not fail.
    set_rules(&pool, &w, &["goods_receipt"]).await.unwrap();
    let (_, r1) = receive(&pool, &w, "10", "2").await;
    assert_eq!(journals(&pool, &w, "goods_receipt", r1).await.len(), 1);
    let dl = deliver(&pool, &w, "4").await;
    assert!(journals(&pool, &w, "delivery", dl).await.is_empty());
    // A reversal whose original was never posted posts nothing either.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    deliveries::reverse(&mut tx, &act(w.alice), dl, "x")
        .await
        .unwrap();
    assert_eq!(
        post_event(&mut tx, &act(w.alice), Event::DeliveryReversal, dl)
            .await
            .unwrap(),
        None
    );
    tx.commit().await.unwrap();
    // Switching every rule off turns posting off again.
    set_rules(&pool, &w, &[]).await.unwrap();
    let (_, r2) = receive(&pool, &w, "1", "2").await;
    assert!(journals(&pool, &w, "goods_receipt", r2).await.is_empty());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn supplier_invoice_clears_what_the_receipt_credited(pool: PgPool) {
    let w = world(&pool, "A").await;
    set_rules(&pool, &w, &["goods_receipt"]).await.unwrap();
    let (po, _) = receive(&pool, &w, "60", "2").await;
    assert_eq!(ledger(&pool, &w, w.grni).await, d("-120"));
    // The three-way match: 60 received, 60 invoiced at the order price.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let p = atlas_procurement::get(&mut tx, po).await.unwrap();
    let facts = atlas_finance::ap::PoFacts {
        purchase_order_id: p.header.id,
        company_id: p.header.company_id,
        supplier_id: p.header.supplier_id,
        currency: p.header.currency.clone(),
        status: p.header.status.clone(),
        lines: p
            .lines
            .iter()
            .map(|l| atlas_finance::ap::PoFact {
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
    let inv = atlas_finance::ap::create_invoice(
        &mut tx,
        &act(w.alice),
        atlas_finance::ap::InvoiceInput {
            exchange_rate: None,
            purchase_order_id: po,
            supplier_invoice_number: "INV-1".into(),
            invoice_date: Utc::now().date_naive(),
            due_date: Utc::now().date_naive(),
            lines: vec![atlas_finance::ap::InvoiceLineInput {
                po_line_no: 1,
                quantity: d("60"),
                unit_price: d("2"),
                tax_code_id: None,
                tax_group_id: None,
            }],
        },
        &facts,
    )
    .await
    .unwrap();
    atlas_finance::ap::post_invoice(&mut tx, &act(w.bob), inv.header.id, &facts, None, false)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // Receipt credited 120, invoice debited 120: GRNI is clear, payable holds the liability, no expense was booked.
    assert_eq!(ledger(&pool, &w, w.grni).await, d("0"));
    assert_eq!(ledger(&pool, &w, w.payable).await, d("-120"));
    assert_eq!(ledger(&pool, &w, w.expense).await, d("0"));
    assert_eq!(ledger(&pool, &w, w.inventory).await, d("120"));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn rules_are_validated_and_defaults_come_from_the_starter_chart(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let df = defaults(&mut tx, w.company).await.unwrap();
    let gr = df
        .rules
        .iter()
        .find(|r| r.event_kind == "goods_receipt")
        .unwrap();
    assert_eq!(
        (gr.debit_account_id, gr.credit_account_id),
        (Some(w.inventory), Some(w.grni))
    );
    let cg = df
        .rules
        .iter()
        .find(|r| r.event_kind == "goods_issue_sale")
        .unwrap();
    assert_eq!(
        (cg.debit_account_id, cg.credit_account_id),
        (Some(w.cogs), Some(w.inventory))
    );
    drop(tx);
    // The receipt rule must credit the GRNI account the AP posting uses.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let wrong = put_rules(
        &mut tx,
        &act(w.alice),
        RulesInput {
            company_id: w.company,
            currency: "EUR".into(),
            rules: vec![RuleInput {
                event_kind: "goods_receipt".into(),
                debit_account_id: w.inventory,
                credit_account_id: w.payable,
            }],
        },
    )
    .await;
    assert!(matches!(wrong, Err(ApiError::Conflict(_))));
    let unknown = put_rules(
        &mut tx,
        &act(w.alice),
        RulesInput {
            company_id: w.company,
            currency: "EUR".into(),
            rules: vec![RuleInput {
                event_kind: "nope".into(),
                debit_account_id: w.inventory,
                credit_account_id: w.cogs,
            }],
        },
    )
    .await;
    assert!(matches!(unknown, Err(ApiError::Validation(_))));
    let header: Uuid = sqlx::query_scalar("SELECT id FROM accounts WHERE code = '1000'")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let hdr = put_rules(
        &mut tx,
        &act(w.alice),
        RulesInput {
            company_id: w.company,
            currency: "EUR".into(),
            rules: vec![RuleInput {
                event_kind: "stock_adjustment".into(),
                debit_account_id: header,
                credit_account_id: w.cogs,
            }],
        },
    )
    .await;
    assert!(matches!(hdr, Err(ApiError::Validation(_))));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn transfers_carry_cost_and_completions_and_counts_post(pool: PgPool) {
    let w = world(&pool, "A").await;
    set_rules(
        &pool,
        &w,
        &["goods_receipt", "production_receipt", "stock_adjustment"],
    )
    .await
    .unwrap();
    receive(&pool, &w, "10", "2").await;
    receive(&pool, &w, "10", "4").await;
    // Transfer 4 of 20 (value 60): 12.00 moves, the company total stays 60.
    let a = act(w.alice);
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let wh2 = atlas_organisation::create_warehouse(
        &mut tx,
        &a,
        atlas_organisation::NewWarehouse {
            company_id: w.company,
            code: "B".into(),
            name: "B".into(),
        },
    )
    .await
    .unwrap();
    atlas_inventory::transfers::create(
        &mut tx,
        &a,
        atlas_inventory::transfers::TransferInput {
            from_warehouse_id: w.wh,
            to_warehouse_id: wh2.id,
            notes: None,
            lines: vec![atlas_inventory::transfers::TransferLineInput {
                product_id: w.product,
                quantity: d("4"),
            }],
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(balance(&pool, &w).await, (d("16"), d("48")));
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let rep = valuation_report(&mut tx, &ValuationParams::default())
        .await
        .unwrap();
    assert_eq!(rep.total_value, d("60"));
    assert_eq!(rep.rows.len(), 2);
    drop(tx);

    // A count finds 2 more (gain at the average 3.00 = 6.00): debit inventory, credit the adjustment account.
    let count = Uuid::new_v4();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    post(
        &mut tx,
        &Posting {
            product_id: w.product,
            warehouse_id: w.wh,
            quantity: d("2"),
            movement_type: "adjustment",
            source_type: "stock_count",
            source_id: count,
            created_by: w.alice,
        },
    )
    .await
    .unwrap();
    let je = post_event(&mut tx, &a, Event::CountAdjustment, count)
        .await
        .unwrap()
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        lines(&pool, &w, je).await,
        (vec![(w.inventory, d("6"))], vec![(w.cogs, d("6"))])
    );
    // A later loss runs the other way.
    let count2 = Uuid::new_v4();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    post(
        &mut tx,
        &Posting {
            product_id: w.product,
            warehouse_id: w.wh,
            quantity: d("-1"),
            movement_type: "adjustment",
            source_type: "stock_count",
            source_id: count2,
            created_by: w.alice,
        },
    )
    .await
    .unwrap();
    let je = post_event(&mut tx, &a, Event::CountAdjustment, count2)
        .await
        .unwrap()
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        lines(&pool, &w, je).await,
        (vec![(w.cogs, d("3"))], vec![(w.inventory, d("3"))])
    );

    // Completion: components issued at average, the finished product received at what they cost. Dr FG, Cr components.
    let completion = Uuid::new_v4();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    post(
        &mut tx,
        &Posting {
            product_id: w.product,
            warehouse_id: w.wh,
            quantity: d("-6"),
            movement_type: "issue",
            source_type: "production_completion",
            source_id: completion,
            created_by: w.alice,
        },
    )
    .await
    .unwrap();
    let consumed: Decimal =
        sqlx::query_scalar("SELECT -sum(value) FROM stock_movements WHERE source_id = $1")
            .bind(completion)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(consumed, d("18"));
    post_valued(
        &mut tx,
        &Posting {
            product_id: w.product,
            warehouse_id: wh2.id,
            quantity: d("3"),
            movement_type: "receipt",
            source_type: "production_completion",
            source_id: completion,
            created_by: w.alice,
        },
        None,
        Cost::Total(consumed),
    )
    .await
    .unwrap();
    let je = post_event(&mut tx, &a, Event::Completion, completion)
        .await
        .unwrap()
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        lines(&pool, &w, je).await,
        (vec![(w.inventory, d("18"))], vec![(w.inventory, d("18"))])
    );
    // Posting the same document again writes nothing new.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert_eq!(
        post_event(&mut tx, &a, Event::Completion, completion)
            .await
            .unwrap(),
        Some(je)
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn tenants_cannot_see_each_others_rules_links_or_values(pool: PgPool) {
    let a = world(&pool, "A").await;
    let b = world(&pool, "B").await;
    set_rules(&pool, &a, &["goods_receipt"]).await.unwrap();
    let (_, r1) = receive(&pool, &a, "10", "2").await;
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert!(list_rules(&mut tx, a.company).await.unwrap().is_empty());
    assert!(document_journals(&mut tx, "goods_receipt", r1)
        .await
        .unwrap()
        .is_empty());
    let rep = valuation_report(&mut tx, &ValuationParams::default())
        .await
        .unwrap();
    assert!(rep.rows.is_empty() && rep.reconciliation.is_empty());
    // B cannot write rules for A's company either: its accounts are invisible, so the company does not exist for B.
    let r = put_rules(
        &mut tx,
        &act(b.alice),
        RulesInput {
            company_id: a.company,
            currency: "EUR".into(),
            rules: vec![],
        },
    )
    .await;
    assert!(matches!(r, Err(ApiError::Validation(_))));
}
