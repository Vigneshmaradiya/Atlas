//! Tax engine (ADR 0020): codes and groups on sales and purchase documents, inclusive and exclusive pricing, rounding
//! modes, posting per tax code, reversal, exemption, the tax summary against the ledger, and tenant isolation.
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_finance::ar::*;
use atlas_finance::journal;
use atlas_finance::*;
use atlas_inventory::{post, Posting};
use atlas_sales::deliveries::{self, DeliveryInput, DeliveryLineInput};
use atlas_sales::orders::{self, ConfirmInput, OrderInput};
use atlas_sales::{ListParams, SalesLineInput};
use atlas_tax::report::{self, DocumentParams, ReportParams};
use atlas_tax::{TaxCodeAccountInput, TaxCodeInput, TaxGroupInput};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::PgPool;
use std::collections::HashMap;
use std::str::FromStr;
use uuid::Uuid;

struct W {
    tenant: Uuid,
    company: Uuid,
    customer: Uuid,
    product: Uuid,
    warehouse: Uuid,
    alice: Uuid,
    bob: Uuid,
    carol: Uuid,
    codes: HashMap<&'static str, Uuid>,
    groups: HashMap<&'static str, Uuid>,
    /// Tax payable accounts: S20, I20 and the T1 account are shared; A10 and B5 have their own.
    t1: Uuid,
    t2: Uuid,
    t3: Uuid,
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

fn code_input(code: &str, rate: &str, kind: &str, inclusive: bool) -> TaxCodeInput {
    TaxCodeInput {
        code: code.into(),
        name: format!("{code} test"),
        rate: d(rate),
        kind: kind.into(),
        price_inclusive: inclusive,
        valid_from: None,
        valid_to: None,
    }
}

/// A tenant with three users, a chart, open periods 2026-01 and 2026-03, the AR mapping, tax codes with tax accounts
/// (S20 20% excl, I20 20% incl, A10 10%, B5 5%, Z7 7% with no account, PIN 10% input, PINC inclusive input), a group G15
/// (A10 + B5), 100 in stock and a customer. No order yet.
async fn world(pool: &PgPool, name: &str) -> W {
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
    let header: Uuid = sqlx::query_scalar("SELECT id FROM accounts WHERE code = '2000'")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let mut tax_accts = Vec::new();
    for code in ["2301", "2302", "2303"] {
        tax_accts.push(
            create_account(
                &mut tx,
                &a,
                AccountInput {
                    company_id: co.id,
                    code: code.into(),
                    name: format!("Tax payable {code}"),
                    account_type: "liability".into(),
                    postable: true,
                    parent_id: Some(header),
                    requires_cost_centre: false,
                },
            )
            .await
            .unwrap()
            .id,
        );
    }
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
    let mut codes = HashMap::new();
    for (c, rate, kind, inc, acct) in [
        ("S20", "20", "output", false, Some(0)),
        ("I20", "20", "output", true, Some(0)),
        ("A10", "10", "output", false, Some(1)),
        ("B5", "5", "output", false, Some(2)),
        ("Z7", "7", "output", false, None),
        ("PIN", "10", "input", false, None),
        ("PINC", "10", "input", true, None),
    ] {
        let t = atlas_tax::create_code(&mut tx, &a, code_input(c, rate, kind, inc))
            .await
            .unwrap();
        if let Some(i) = acct {
            atlas_tax::set_code_account(
                &mut tx,
                &a,
                t.id,
                TaxCodeAccountInput {
                    company_id: co.id,
                    account_id: tax_accts[i],
                },
            )
            .await
            .unwrap();
        }
        codes.insert(c, t.id);
    }
    let g15 = atlas_tax::create_group(
        &mut tx,
        &a,
        TaxGroupInput {
            code: "G15".into(),
            name: "A10 and B5".into(),
            compounding: false,
            tax_code_ids: vec![codes["A10"], codes["B5"]],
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
            quantity: d("1000"),
            movement_type: "receipt",
            source_type: "test",
            source_id: Uuid::new_v4(),
            created_by: alice,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    W {
        tenant,
        company: co.id,
        customer: cu.id,
        product: p1.id,
        warehouse: wh.id,
        alice,
        bob,
        carol,
        codes,
        groups: HashMap::from([("G15", g15.id)]),
        t1: tax_accts[0],
        t2: tax_accts[1],
        t3: tax_accts[2],
    }
}

struct Doc {
    order: Uuid,
    line: Uuid,
}

/// A confirmed order of 10 x `price` with the given tax selection.
async fn order(pool: &PgPool, w: &W, price: &str, code: Option<&str>, group: Option<&str>) -> Doc {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let a = act(w.alice);
    let o = orders::create(
        &mut tx,
        &a,
        OrderInput {
            order_date: None,
            exchange_rate: None,
            customer_id: w.customer,
            warehouse_id: w.warehouse,
            currency: Some("USD".into()),
            delivery_date: None,
            notes: None,
            reserve_stock: Some(false),
            lines: vec![SalesLineInput {
                product_id: w.product,
                quantity: d("10"),
                unit_price: d(price),
                tax_code_id: code.map(|c| w.codes[c]),
                tax_group_id: group.map(|g| w.groups[g]),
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
    Doc {
        order: o.header.id,
        line: o.lines[0].id,
    }
}

async fn deliver(pool: &PgPool, w: &W, o: &Doc) -> Uuid {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let dl = deliveries::create(
        &mut tx,
        &act(w.alice),
        o.order,
        DeliveryInput {
            delivered_on: None,
            notes: None,
            lines: vec![DeliveryLineInput {
                sales_order_line_id: o.line,
                quantity: d("10"),
            }],
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    dl.header.id
}

async fn facts(pool: &PgPool, w: &W, o: &Doc) -> SoFacts {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let ord = orders::get(&mut tx, o.order).await.unwrap();
    let page = deliveries::list(&mut tx, &ListParams::default(), Some(o.order))
        .await
        .unwrap();
    let mut lines = Vec::new();
    for h in page.items.iter().filter(|h| h.reversal_reason.is_none()) {
        let dl = deliveries::get(&mut tx, h.id).await.unwrap();
        for l in dl.lines {
            let ol = ord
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
                tax_code_id: ol.tax_code_id,
                tax_group_id: ol.tax_group_id,
            });
        }
    }
    SoFacts {
        sales_order_id: o.order,
        company_id: ord.header.company_id,
        customer_id: ord.header.customer_id,
        currency: ord.header.currency,
        lines,
    }
}

/// Enters an invoice of all 10 delivered; `rate` is an ad-hoc override.
async fn invoice(pool: &PgPool, w: &W, o: &Doc, dl: Uuid, rate: Option<&str>) -> CustomerInvoice {
    let f = facts(pool, w, o).await;
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let i = create_invoice(
        &mut tx,
        &act(w.alice),
        CustomerInvoiceInput {
            exchange_rate: None,
            sales_order_id: o.order,
            invoice_date: date("2026-01-10"),
            due_date: None,
            lines: vec![CustomerInvoiceLineInput {
                delivery_id: dl,
                sales_order_line_id: o.line,
                quantity: d("10"),
                tax_rate: rate.map(d),
                tax_code_id: None,
                tax_group_id: None,
            }],
        },
        &f,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    i
}

async fn post_inv(pool: &PgPool, w: &W, o: &Doc, id: Uuid) -> Result<CustomerInvoice, ApiError> {
    let f = facts(pool, w, o).await;
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let r = post_invoice(&mut tx, &act(w.bob), id, &f).await;
    if r.is_ok() {
        tx.commit().await.unwrap();
    }
    r
}

/// (debit, credit) per account of a journal entry, with the totals checked to balance.
async fn entry(pool: &PgPool, w: &W, id: Uuid) -> HashMap<Uuid, (Decimal, Decimal)> {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let e = journal::get(&mut tx, id).await.unwrap();
    let dr: Decimal = e.lines.iter().map(|l| l.debit).sum();
    let cr: Decimal = e.lines.iter().map(|l| l.credit).sum();
    assert_eq!(dr, cr, "the entry balances");
    e.lines
        .iter()
        .map(|l| (l.account_id, (l.debit, l.credit)))
        .collect()
}

async fn summary(pool: &PgPool, w: &W, from: &str, to: &str) -> atlas_tax::report::TaxSummary {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    report::summary(
        &mut tx,
        &ReportParams {
            from: Some(date(from)),
            to: Some(date(to)),
            company_id: None,
        },
    )
    .await
    .unwrap()
}

/// credit - debit on an account for entries dated within the range, from the ledger itself.
async fn ledger(pool: &PgPool, w: &W, account: Uuid, from: &str, to: &str) -> Decimal {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    sqlx::query_scalar(
        "SELECT COALESCE(SUM(l.credit - l.debit), 0) FROM journal_lines l JOIN journal_entries e ON e.id = l.entry_id
          WHERE l.account_id = $1 AND e.entry_date BETWEEN $2 AND $3",
    )
    .bind(account)
    .bind(date(from))
    .bind(date(to))
    .fetch_one(&mut *tx)
    .await
    .unwrap()
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn exclusive_code_posts_net_revenue_and_tax_payable_and_void_mirrors(pool: PgPool) {
    let w = world(&pool, "A").await;
    let o = order(&pool, &w, "10", Some("S20"), None).await;
    let dl = deliver(&pool, &w, &o).await;
    let i = invoice(&pool, &w, &o, dl, None).await;
    assert_eq!(
        (i.header.subtotal, i.header.tax_total, i.header.total),
        (d("100"), d("20"), d("120"))
    );
    assert_eq!((i.taxes.len(), i.taxes[0].amount), (1, d("20")));
    let p = post_inv(&pool, &w, &o, i.header.id).await.unwrap();
    let e = entry(&pool, &w, p.header.journal_entry_id.unwrap()).await;
    let accts: Vec<Uuid> = e.keys().copied().collect();
    assert_eq!(accts.len(), 3);
    assert_eq!(e[&w.t1], (d("0"), d("20")));
    assert!(e.values().any(|v| *v == (d("120"), d("0"))));
    assert!(e.values().any(|v| *v == (d("0"), d("100"))));

    // Report: January shows 20 of output tax and equals the ledger on the tax account.
    let jan = summary(&pool, &w, "2026-01-01", "2026-01-31").await;
    assert_eq!(
        (jan.output_tax, jan.input_tax, jan.net_payable),
        (d("20"), d("0"), d("20"))
    );
    assert_eq!(
        (jan.rows[0].code.as_str(), jan.rows[0].base),
        ("S20", d("100"))
    );
    assert_eq!(
        jan.output_tax,
        ledger(&pool, &w, w.t1, "2026-01-01", "2026-01-31").await
    );

    // Void in March: the reversal mirrors every line, and the report counts it negatively in March.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let v = void_invoice(
        &mut tx,
        &act(w.carol),
        i.header.id,
        VoidInput {
            entry_date: Some(date("2026-03-05")),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let r = entry(&pool, &w, v.header.void_entry_id.unwrap()).await;
    assert_eq!(r[&w.t1], (d("20"), d("0")));
    let (jan, mar, all) = (
        summary(&pool, &w, "2026-01-01", "2026-01-31").await,
        summary(&pool, &w, "2026-03-01", "2026-03-31").await,
        summary(&pool, &w, "2026-01-01", "2026-12-31").await,
    );
    assert_eq!(
        (jan.output_tax, mar.output_tax, all.output_tax),
        (d("20"), d("-20"), d("0"))
    );
    assert_eq!(
        mar.output_tax,
        ledger(&pool, &w, w.t1, "2026-03-01", "2026-03-31").await
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn inclusive_price_splits_tax_out_of_the_gross(pool: PgPool) {
    let w = world(&pool, "A").await;
    // 10 x 12.00 gross at 20% inclusive: net 100, tax 20, total stays 120.
    let o = order(&pool, &w, "12", Some("I20"), None).await;
    let dl = deliver(&pool, &w, &o).await;
    let i = invoice(&pool, &w, &o, dl, None).await;
    assert!(i.lines[0].tax_inclusive);
    assert_eq!(
        (i.header.subtotal, i.header.tax_total, i.header.total),
        (d("100"), d("20"), d("120"))
    );
    assert_eq!(i.taxes[0].base, d("100"));
    let p = post_inv(&pool, &w, &o, i.header.id).await.unwrap();
    let e = entry(&pool, &w, p.header.journal_entry_id.unwrap()).await;
    assert_eq!(e[&w.t1], (d("0"), d("20")));
    assert!(e.values().any(|v| *v == (d("0"), d("100"))));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_group_books_each_code_to_its_own_account_and_the_report_drills_down(pool: PgPool) {
    let w = world(&pool, "A").await;
    let o = order(&pool, &w, "10", None, Some("G15")).await;
    let dl = deliver(&pool, &w, &o).await;
    let i = invoice(&pool, &w, &o, dl, None).await;
    assert_eq!(i.header.tax_total, d("15"));
    let p = post_inv(&pool, &w, &o, i.header.id).await.unwrap();
    let e = entry(&pool, &w, p.header.journal_entry_id.unwrap()).await;
    assert_eq!((e[&w.t2], e[&w.t3]), ((d("0"), d("10")), (d("0"), d("5"))));
    let s = summary(&pool, &w, "2026-01-01", "2026-01-31").await;
    assert_eq!(s.rows.len(), 2);
    assert_eq!(s.net_payable, d("15"));
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let docs = report::documents(
        &mut tx,
        &DocumentParams {
            from: None,
            to: None,
            company_id: Some(w.company),
            tax_code_id: Some(w.codes["A10"]),
            adhoc: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (
            docs.len(),
            docs[0].number.as_str(),
            docs[0].tax,
            docs[0].base
        ),
        (1, p.header.number.as_str(), d("10"), d("100"))
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn an_exempt_customer_gets_no_tax(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    // A reason is required.
    assert!(matches!(
        atlas_tax::set_exemption(
            &mut tx,
            &act(w.alice),
            "customer",
            w.customer,
            atlas_tax::ExemptionInput {
                exempt: true,
                reason: None
            }
        )
        .await,
        Err(ApiError::Validation(_))
    ));
    atlas_tax::set_exemption(
        &mut tx,
        &act(w.alice),
        "customer",
        w.customer,
        atlas_tax::ExemptionInput {
            exempt: true,
            reason: Some("diplomatic mission".into()),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let o = order(&pool, &w, "10", Some("S20"), None).await;
    let dl = deliver(&pool, &w, &o).await;
    let i = invoice(&pool, &w, &o, dl, None).await;
    assert_eq!((i.header.tax_total, i.header.total), (d("0"), d("100")));
    let p = post_inv(&pool, &w, &o, i.header.id).await.unwrap();
    let e = entry(&pool, &w, p.header.journal_entry_id.unwrap()).await;
    assert_eq!(e.len(), 2);
    assert!(!e.contains_key(&w.t1));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn posting_needs_a_tax_account_and_codes_must_fit_the_side(pool: PgPool) {
    let w = world(&pool, "A").await;
    // Z7 has no tax account: the invoice can be entered but not posted.
    let o = order(&pool, &w, "10", Some("Z7"), None).await;
    let dl = deliver(&pool, &w, &o).await;
    let i = invoice(&pool, &w, &o, dl, None).await;
    let err = post_inv(&pool, &w, &o, i.header.id).await.unwrap_err();
    assert!(
        matches!(err, ApiError::Conflict(ref m) if m.contains("Z7")),
        "{err:?}"
    );
    // An input code on a sales line is refused, and so is a code and a group at once.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let line = |code: Option<&str>, group: Option<&str>| SalesLineInput {
        product_id: w.product,
        quantity: d("1"),
        unit_price: d("1"),
        tax_code_id: code.map(|c| w.codes[c]),
        tax_group_id: group.map(|g| w.groups[g]),
    };
    for lines in [
        vec![line(Some("PIN"), None)],
        vec![line(Some("S20"), Some("G15"))],
    ] {
        let r = orders::create(
            &mut tx,
            &act(w.alice),
            OrderInput {
                order_date: None,
                exchange_rate: None,
                customer_id: w.customer,
                warehouse_id: w.warehouse,
                currency: None,
                delivery_date: None,
                notes: None,
                reserve_stock: Some(false),
                lines,
            },
        )
        .await;
        assert!(matches!(r, Err(ApiError::Validation(_))), "{r:?}");
    }
    // An inactive code is refused too.
    atlas_tax::update_code(
        &mut tx,
        &act(w.alice),
        w.codes["S20"],
        atlas_tax::TaxCodePatch {
            name: None,
            rate: None,
            price_inclusive: None,
            active: Some(false),
            valid_from: None,
            valid_to: None,
        },
    )
    .await
    .unwrap();
    let r = orders::create(
        &mut tx,
        &act(w.alice),
        OrderInput {
            order_date: None,
            exchange_rate: None,
            customer_id: w.customer,
            warehouse_id: w.warehouse,
            currency: None,
            delivery_date: None,
            notes: None,
            reserve_stock: Some(false),
            lines: vec![line(Some("S20"), None)],
        },
    )
    .await;
    assert!(matches!(r, Err(ApiError::Validation(_))), "{r:?}");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn an_old_ad_hoc_rate_still_works_stays_in_revenue_and_is_reported(pool: PgPool) {
    let w = world(&pool, "A").await;
    let o = order(&pool, &w, "10", None, None).await;
    let dl = deliver(&pool, &w, &o).await;
    let i = invoice(&pool, &w, &o, dl, Some("10")).await;
    assert_eq!((i.header.tax_total, i.header.total), (d("10"), d("110")));
    let p = post_inv(&pool, &w, &o, i.header.id).await.unwrap();
    // No tax account for an ad-hoc rate: one revenue line for the gross, as before.
    let e = entry(&pool, &w, p.header.journal_entry_id.unwrap()).await;
    assert_eq!(e.len(), 2);
    let s = summary(&pool, &w, "2026-01-01", "2026-01-31").await;
    assert_eq!(
        (s.rows[0].code.as_str(), s.rows[0].tax),
        ("Ad-hoc", d("10"))
    );
    assert_eq!(s.output_tax, i.header.tax_total);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn rounding_mode_changes_how_a_purchase_order_rounds_and_inclusive_is_refused(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let a = act(w.alice);
    let unit: Uuid = sqlx::query_scalar("SELECT id FROM units_of_measure LIMIT 1")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let sup = atlas_master_data::create_supplier(
        &mut tx,
        &a,
        atlas_master_data::NewSupplier {
            code: "s1".into(),
            name: "Supplier".into(),
            email: None,
            phone: None,
            extensions: None,
        },
    )
    .await
    .unwrap();
    let mut products = Vec::new();
    for n in ["X1", "X2", "X3"] {
        products.push(
            atlas_master_data::create_product(
                &mut tx,
                &a,
                atlas_master_data::NewProduct {
                    extensions: None,
                    sku: n.into(),
                    name: n.into(),
                    unit_id: unit,
                },
            )
            .await
            .unwrap()
            .id,
        );
    }
    let po = |code: &str| atlas_procurement::PurchaseOrderInput {
        order_date: None,
        exchange_rate: None,
        supplier_id: sup.id,
        warehouse_id: w.warehouse,
        currency: Some("USD".into()),
        expected_date: None,
        notes: None,
        extensions: None,
        lines: products
            .iter()
            .map(|p| atlas_procurement::NewLine {
                product_id: *p,
                quantity: d("1"),
                unit_price: d("0.33"),
                tax_rate: None,
                tax_code_id: Some(w.codes[code]),
                tax_group_id: None,
                unit_id: None,
                extensions: None,
            })
            .collect(),
    };
    // Three lines of 0.33 at 10%: 0.03 each per line, 0.10 once per document.
    let per_line = atlas_procurement::create(&mut tx, &a, po("PIN"))
        .await
        .unwrap();
    assert_eq!(per_line.tax_total, d("0.09"));
    assert_eq!(per_line.lines[0].tax_code_id, Some(w.codes["PIN"]));
    assert_eq!(
        atlas_tax::get_settings(&mut tx)
            .await
            .unwrap()
            .rounding_mode,
        "line"
    );
    atlas_tax::set_settings(
        &mut tx,
        &a,
        atlas_tax::TaxSettingsInput {
            rounding_mode: "document".into(),
        },
    )
    .await
    .unwrap();
    let per_doc = atlas_procurement::create(&mut tx, &a, po("PIN"))
        .await
        .unwrap();
    assert_eq!(per_doc.tax_total, d("0.10"));
    // Purchase prices are never inclusive in this slice.
    let r = atlas_procurement::create(&mut tx, &a, po("PINC")).await;
    assert!(matches!(r, Err(ApiError::Validation(_))), "{r:?}");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn tenants_cannot_see_each_others_tax_codes_and_roles_carry_the_permissions(pool: PgPool) {
    let a = world(&pool, "A").await;
    let b = world(&pool, "B").await;
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    let mine = atlas_tax::list_codes(&mut tx).await.unwrap();
    assert!(mine.iter().all(|c| c.id != a.codes["S20"]));
    assert!(matches!(
        atlas_tax::get_code(&mut tx, a.codes["S20"]).await,
        Err(ApiError::NotFound(_))
    ));
    // The same code string exists in both tenants without clashing.
    assert!(mine.iter().any(|c| c.code == "S20"));
    drop(tx);
    // Standard roles: the accountant writes tax codes, everyone reads them and the report.
    let mut c = pool.acquire().await.unwrap();
    sqlx::query("SELECT atlas_seed_standard_roles($1)")
        .bind(a.tenant)
        .execute(&mut *c)
        .await
        .unwrap();
    let has = |role: &'static str, perm: &'static str| {
        let tenant = a.tenant;
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT 1 FROM role_permissions rp JOIN roles r ON r.tenant_id = rp.tenant_id AND r.id = rp.role_id
                  WHERE rp.tenant_id = $1 AND r.name = $2 AND rp.permission_code = $3)",
            )
            .bind(tenant)
            .bind(role)
            .bind(perm)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    assert!(has("accountant", "tax_code.write").await);
    assert!(has("accountant", "posting_rule.write").await);
    assert!(!has("viewer", "tax_code.write").await);
    assert!(has("viewer", "tax_report.read").await);
    assert!(has("viewer", "tax_code.read").await);
}
