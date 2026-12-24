//! Breaker attacks on workflow `open` for supplier invoices.
#![allow(dead_code, unused_imports)] // helpers copied from payables.rs; not all are used here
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

async fn wf_role(pool: &PgPool, w: &W, holders: &[Uuid]) -> Uuid {
    let role: Uuid = sqlx::query_scalar(
        "INSERT INTO roles (tenant_id, name) VALUES ($1, 'ap-approver') RETURNING id",
    )
    .bind(w.tenant)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, 'supplier_invoice.post')")
        .bind(w.tenant).bind(role).execute(pool).await.unwrap();
    for h in holders {
        sqlx::query("INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES ($1, $2, $3)")
            .bind(w.tenant)
            .bind(h)
            .bind(role)
            .execute(pool)
            .await
            .unwrap();
    }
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
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    atlas_workflow::publish(
        &mut tx,
        &act(w.bob),
        "supplier_invoice",
        atlas_workflow::DefinitionInput { steps: vec![step] },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    role
}

/// A rejection by one approver must not be undone by a second approver (decided document acted on again): the invoice
/// must stay unpostable.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_rejected_invoice_cannot_be_approved_and_posted_by_someone_else(pool: PgPool) {
    let w = world(&pool, "brkrej2", true).await;
    wf_role(&pool, &w, &[w.carol, w.bob]).await;
    let id = enter(&pool, &w, "INV-REJ", "60", "2", "2026-01-10", "2026-02-10")
        .await
        .unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let doc = atlas_finance::ap::workflow_doc(&mut tx, id).await.unwrap();
    atlas_workflow::decide(&mut tx, &act(w.carol), &doc, false, Some("wrong supplier"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let second = atlas_workflow::decide(&mut tx, &act(w.bob), &doc, true, None).await;
    tx.commit().await.unwrap();
    let posted = post_inv(&pool, &w, w.bob, id, None, false).await;
    assert!(
        second.is_err() && posted.is_err(),
        "rejected by carol, approved by bob (second ok={}), posted ok={}",
        second.is_ok(),
        posted.is_ok()
    );
}

/// The rejection stays visible in the timeline and offers no Approve.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_rejected_invoice_stays_rejected_in_its_timeline(pool: PgPool) {
    let w = world(&pool, "brkrej", true).await;
    wf_role(&pool, &w, &[w.carol, w.bob]).await;
    let id = enter(&pool, &w, "INV-REJ", "60", "2", "2026-01-10", "2026-02-10")
        .await
        .unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let doc = atlas_finance::ap::workflow_doc(&mut tx, id).await.unwrap();
    atlas_workflow::decide(&mut tx, &act(w.carol), &doc, false, Some("wrong supplier"))
        .await
        .unwrap();
    let t = atlas_workflow::timeline(&mut tx, &doc, w.bob, true)
        .await
        .unwrap()
        .unwrap();
    assert!(
        !t.history.is_empty(),
        "the rejection vanished from the timeline"
    );
    assert_ne!(
        t.status, "not_started",
        "a rejected invoice reads 'not started'"
    );
    assert!(
        !t.can_act,
        "another approver is offered Approve on a rejected invoice"
    );
}
