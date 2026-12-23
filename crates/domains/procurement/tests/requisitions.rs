mod common;
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_master_data::custom_fields::{create_field_def, NewFieldDef};
use atlas_procurement::requisitions::*;
use atlas_procurement::{cancel, get as get_order};
use common::*;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

fn act(id: Uuid) -> Actor<'static> {
    Actor {
        user_id: id,
        request_id: "t",
    }
}

fn line(product: Uuid, qty: &str) -> RequisitionLineInput {
    RequisitionLineInput {
        product_id: product,
        quantity: d(qty),
        notes: None,
    }
}

fn req(w: &W, lines: Vec<RequisitionLineInput>) -> RequisitionInput {
    RequisitionInput {
        warehouse_id: w.warehouse,
        needed_by: None,
        reason: Some(" Line stock is low ".into()),
        estimated_amount: None,
        lines,
    }
}

fn prices(r: &Requisition, price: &str) -> Vec<PriceInput> {
    r.lines
        .iter()
        .map(|l| PriceInput {
            requisition_line_id: l.id,
            unit_price: d(price),
            tax_rate: Some(d("18")),
            extensions: None,
        })
        .collect()
}

fn convert_input(w: &W, r: &Requisition) -> ConvertInput {
    ConvertInput {
        supplier_id: w.supplier,
        currency: None,
        expected_date: None,
        notes: None,
        extensions: None,
        prices: prices(r, "10"),
    }
}

/// A submitted-and-approved requisition in its own committed transaction.
async fn approved(pool: &PgPool, w: &W) -> Requisition {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let r = create_requisition(
        &mut tx,
        &act(w.user),
        req(w, vec![line(w.p1, "5"), line(w.p2, "2.5")]),
    )
    .await
    .unwrap();
    submit(&mut tx, &act(w.user), r.header.id).await.unwrap();
    let r = approve(&mut tx, &act(w.approver), r.header.id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    r
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn input_is_validated_and_a_draft_can_be_replaced(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let a = act(w.user);
    for (name, input) in [
        ("no lines", req(&w, vec![])),
        (
            "duplicate product",
            req(&w, vec![line(w.p1, "1"), line(w.p1, "2")]),
        ),
        ("zero quantity", req(&w, vec![line(w.p1, "0")])),
        ("five decimals", req(&w, vec![line(w.p1, "1.00001")])),
        (
            "unknown warehouse",
            RequisitionInput {
                warehouse_id: Uuid::new_v4(),
                ..req(&w, vec![line(w.p1, "1")])
            },
        ),
        ("unknown product", req(&w, vec![line(Uuid::new_v4(), "1")])),
    ] {
        let r = create_requisition(&mut tx, &a, input).await;
        assert!(matches!(r, Err(ApiError::Validation(_))), "{name}: {r:?}");
    }
    let r = create_requisition(&mut tx, &a, req(&w, vec![line(w.p1, "1")]))
        .await
        .unwrap();
    assert_eq!(
        (r.header.status.as_str(), r.header.number.as_str()),
        ("draft", "PR-000001")
    );
    assert_eq!(r.header.reason.as_deref(), Some("Line stock is low"));
    let r2 = update_draft(
        &mut tx,
        &a,
        r.header.id,
        req(&w, vec![line(w.p2, "3"), line(w.p1, "4")]),
    )
    .await
    .unwrap();
    assert_eq!(
        r2.lines
            .iter()
            .map(|l| (l.sku.clone(), l.quantity.to_string()))
            .collect::<Vec<_>>()
            .len(),
        2
    );
    assert_eq!(r2.lines[0].line_no, 1);
    // Numbers continue per company.
    let again = create_requisition(&mut tx, &a, req(&w, vec![line(w.p1, "1")]))
        .await
        .unwrap();
    assert_eq!(again.header.number, "PR-000002");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn approval_needs_someone_else_and_rejection_needs_a_reason(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = create_requisition(&mut tx, &act(w.user), req(&w, vec![line(w.p1, "1")]))
        .await
        .unwrap();
    let id = r.header.id;
    // Not submitted yet.
    assert!(matches!(
        approve(&mut tx, &act(w.approver), id).await,
        Err(ApiError::Conflict(_))
    ));
    // Only the creator submits.
    assert!(matches!(
        submit(&mut tx, &act(w.approver), id).await,
        Err(ApiError::Conflict(_))
    ));
    submit(&mut tx, &act(w.user), id).await.unwrap();
    // Submitted: frozen for edits, and the creator cannot decide.
    assert!(matches!(
        update_draft(&mut tx, &act(w.user), id, req(&w, vec![line(w.p1, "2")])).await,
        Err(ApiError::Conflict(_))
    ));
    let e = approve(&mut tx, &act(w.user), id).await.unwrap_err();
    assert!(
        matches!(&e, ApiError::Conflict(m) if m.contains("segregation")),
        "{e:?}"
    );
    assert!(matches!(
        reject(
            &mut tx,
            &act(w.approver),
            id,
            Rejection {
                reason: "  ".into()
            }
        )
        .await,
        Err(ApiError::Validation(_))
    ));
    let r = reject(
        &mut tx,
        &act(w.approver),
        id,
        Rejection {
            reason: "Use stock from the other site".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (
            r.header.status.as_str(),
            r.header.decision_reason.as_deref()
        ),
        ("rejected", Some("Use stock from the other site"))
    );
    // A rejected requisition is final: nothing moves it on.
    assert!(matches!(
        approve(&mut tx, &act(w.approver), id).await,
        Err(ApiError::Conflict(_))
    ));
    assert!(matches!(
        cancel_requisition(&mut tx, &act(w.user), id).await,
        Err(ApiError::Conflict(_))
    ));
    let r = convert(
        &mut tx,
        &act(w.approver),
        id,
        ConvertInput {
            prices: vec![],
            ..convert_input(&w, &r)
        },
    )
    .await;
    assert!(matches!(r, Err(ApiError::Conflict(_))));
}

async fn cancel_requisition(
    tx: &mut sqlx::PgConnection,
    a: &Actor<'_>,
    id: Uuid,
) -> Result<Requisition, ApiError> {
    atlas_procurement::requisitions::cancel(tx, a, id, false).await
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn conversion_makes_one_draft_order_and_cancelling_it_gives_the_requisition_back(
    pool: PgPool,
) {
    let w = world(&pool, "A").await;
    let r = approved(&pool, &w).await;
    let id = r.header.id;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();

    // A price for every line, exactly once; a failed conversion changes nothing.
    let mut short = convert_input(&w, &r);
    short.prices.pop();
    assert!(matches!(
        convert(&mut tx, &act(w.user), id, short).await,
        Err(ApiError::Validation(_))
    ));
    let mut twice = convert_input(&w, &r);
    twice.prices.push(PriceInput {
        requisition_line_id: r.lines[0].id,
        unit_price: d("1"),
        tax_rate: None,
        extensions: None,
    });
    assert!(matches!(
        convert(&mut tx, &act(w.user), id, twice).await,
        Err(ApiError::Validation(_))
    ));
    let mut foreign = convert_input(&w, &r);
    foreign.prices[0].requisition_line_id = Uuid::new_v4();
    assert!(matches!(
        convert(&mut tx, &act(w.user), id, foreign).await,
        Err(ApiError::Validation(_))
    ));
    assert_eq!(get(&mut tx, id).await.unwrap().header.status, "approved");

    let order = convert(&mut tx, &act(w.user), id, convert_input(&w, &r))
        .await
        .unwrap();
    assert_eq!(order.header.status, "draft");
    assert_eq!(order.header.warehouse_id, w.warehouse);
    assert_eq!(
        order.header.notes.as_deref(),
        Some("From requisition PR-000001")
    );
    assert_eq!(order.lines.len(), 2);
    assert_eq!(
        (
            order.lines[0].quantity.to_string(),
            order.lines[0].unit_price.to_string()
        ),
        ("5.0000".into(), "10.0000".into())
    );
    let after = get(&mut tx, id).await.unwrap();
    assert_eq!(
        (after.header.status.as_str(), after.header.purchase_order_id),
        ("converted", Some(order.header.id))
    );
    assert_eq!(
        after.header.purchase_order_number.as_deref(),
        Some(order.header.number.as_str())
    );
    // Converted once only.
    assert!(matches!(
        convert(&mut tx, &act(w.user), id, convert_input(&w, &r)).await,
        Err(ApiError::Conflict(_))
    ));
    assert!(matches!(
        cancel_requisition(&mut tx, &act(w.user), id).await,
        Err(ApiError::Conflict(_))
    ));

    // Editing the order draft replaces its lines; the link survives because it lives on the requisition.
    atlas_procurement::update_draft(
        &mut tx,
        &act(w.user),
        order.header.id,
        atlas_procurement::PurchaseOrderInput {
            order_date: None,
            exchange_rate: None,
            notes: Some("changed".into()),
            ..input(&w, vec![line_po(&w)])
        },
    )
    .await
    .unwrap();
    assert_eq!(
        get(&mut tx, id).await.unwrap().header.purchase_order_id,
        Some(order.header.id)
    );

    // Cancelling the order returns the requisition to approved, link cleared, audited; it can be converted again.
    cancel(&mut tx, &act(w.user), order.header.id)
        .await
        .unwrap();
    let back = get(&mut tx, id).await.unwrap();
    assert_eq!(
        (back.header.status.as_str(), back.header.purchase_order_id),
        ("approved", None)
    );
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE action = 'purchase_requisition.reopened' AND entity_id = $1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 1);
    let second = convert(&mut tx, &act(w.user), id, convert_input(&w, &r))
        .await
        .unwrap();
    assert_ne!(second.header.id, order.header.id);
    assert_eq!(
        get_order(&mut tx, second.header.id)
            .await
            .unwrap()
            .header
            .status,
        "draft"
    );
}

fn line_po(w: &W) -> atlas_procurement::NewLine {
    common::line(w.p1, "1", "1")
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_required_order_custom_field_must_be_supplied_at_conversion(pool: PgPool) {
    let w = world(&pool, "A").await;
    let r = approved(&pool, &w).await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    create_field_def(
        &mut tx,
        &act(w.user),
        NewFieldDef {
            entity: "purchase_order".into(),
            key: "cost_centre".into(),
            label: "Cost centre".into(),
            kind: "text".into(),
            required: true,
            options: vec![],
            max_length: None,
            scale: None,
            position: None,
        },
    )
    .await
    .unwrap();
    let e = convert(&mut tx, &act(w.user), r.header.id, convert_input(&w, &r))
        .await
        .unwrap_err();
    assert!(
        matches!(&e, ApiError::Validation(m) if m.contains("Cost centre")),
        "{e:?}"
    );
    tx.rollback().await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    create_field_def(
        &mut tx,
        &act(w.user),
        NewFieldDef {
            entity: "purchase_order".into(),
            key: "cost_centre".into(),
            label: "Cost centre".into(),
            kind: "text".into(),
            required: true,
            options: vec![],
            max_length: None,
            scale: None,
            position: None,
        },
    )
    .await
    .unwrap();
    let order = convert(
        &mut tx,
        &act(w.user),
        r.header.id,
        ConvertInput {
            extensions: json!({ "cost_centre": "C9" }).as_object().cloned(),
            ..convert_input(&w, &r)
        },
    )
    .await
    .unwrap();
    assert_eq!(order.header.extensions, json!({ "cost_centre": "C9" }));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn two_conversions_racing_make_one_order(pool: PgPool) {
    let w = world(&pool, "A").await;
    let r = approved(&pool, &w).await;
    let id = r.header.id;
    let run = || {
        let (pool, tenant, supplier, who) = (pool.clone(), w.tenant, w.supplier, w.user);
        let prices = prices(&r, "10");
        tokio::spawn(async move {
            let mut tx = begin_tenant(&pool, tenant).await.unwrap();
            let r = convert(
                &mut tx,
                &act(who),
                id,
                ConvertInput {
                    supplier_id: supplier,
                    currency: None,
                    expected_date: None,
                    notes: None,
                    extensions: None,
                    prices,
                },
            )
            .await
            .map(|_| ());
            if r.is_ok() {
                tx.commit().await.unwrap();
            }
            r
        })
    };
    let (a, b) = (run(), run());
    let results = [a.await.unwrap(), b.await.unwrap()];
    assert_eq!(
        results.iter().filter(|r| r.is_ok()).count(),
        1,
        "{results:?}"
    );
    let orders: i64 = sqlx::query_scalar("SELECT count(*) FROM purchase_orders")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(orders, 1);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn the_database_refuses_moves_and_edits_the_code_would_not_make(pool: PgPool) {
    let w = world(&pool, "A").await;
    let r = approved(&pool, &w).await;
    let (id, line_id) = (r.header.id, r.lines[0].id);
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = sqlx::query("UPDATE purchase_requisitions SET status = 'draft' WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await;
    assert!(r.is_err(), "approved cannot go back to draft");
    tx.rollback().await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = sqlx::query("UPDATE purchase_requisitions SET reason = 'sneaky' WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await;
    assert!(r.is_err(), "content is frozen outside a draft");
    tx.rollback().await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = sqlx::query("UPDATE purchase_requisition_lines SET quantity = 99 WHERE id = $1")
        .bind(line_id)
        .execute(&mut *tx)
        .await;
    assert!(r.is_err(), "lines are frozen outside a draft");
    tx.rollback().await.unwrap();
    // Another tenant sees none of it.
    let other = world(&pool, "B").await;
    let mut tx = begin_tenant(&pool, other.tenant).await.unwrap();
    assert!(matches!(get(&mut tx, id).await, Err(ApiError::NotFound(_))));
    assert_eq!(
        list(&mut tx, &ListParams::default()).await.unwrap().total,
        0
    );
}

fn policy(min: Option<&str>) -> RequisitionPolicyInput {
    RequisitionPolicyInput {
        currency: "inr".into(),
        min_amount: min.map(d),
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_requisition_above_the_threshold_needs_two_different_approvers(pool: PgPool) {
    let w = world(&pool, "A").await;
    let second: Uuid = sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', 'second') RETURNING id",
    )
    .bind(w.tenant)
    .fetch_one(&pool)
    .await
    .unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let (me, one, two) = (act(w.user), act(w.approver), act(second));

    // Bad policies are refused; a good one is stored with an upper-cased currency.
    for bad in ["0", "-5", "10.123"] {
        let r = put_policy(&mut tx, &me, policy(Some(bad))).await;
        assert!(matches!(r, Err(ApiError::Validation(_))), "{bad}: {r:?}");
    }
    let p = put_policy(&mut tx, &me, policy(Some("1000")))
        .await
        .unwrap();
    assert_eq!(p.currency.as_deref(), Some("INR"));

    let with = |amount: Option<&str>| RequisitionInput {
        estimated_amount: amount.map(d),
        ..req(&w, vec![line(w.p1, "1")])
    };
    // With a policy set, an estimate is needed to submit.
    let r = create_requisition(&mut tx, &me, with(None)).await.unwrap();
    let e = submit(&mut tx, &me, r.header.id).await;
    assert!(matches!(e, Err(ApiError::Validation(_))), "{e:?}");

    // Below the threshold: one approval, as before.
    let small = create_requisition(&mut tx, &me, with(Some("999.99")))
        .await
        .unwrap();
    let s = submit(&mut tx, &me, small.header.id).await.unwrap();
    assert_eq!(s.header.approvals_required, 1);
    let s = approve(&mut tx, &one, small.header.id).await.unwrap();
    assert_eq!(s.header.status, "approved");
    assert_eq!(s.approvals.len(), 1);

    // At the threshold: two approvals from two different people, neither the creator.
    let big = create_requisition(&mut tx, &me, with(Some("1000")))
        .await
        .unwrap();
    let id = big.header.id;
    let s = submit(&mut tx, &me, id).await.unwrap();
    assert_eq!(s.header.approvals_required, 2);
    assert!(matches!(
        approve(&mut tx, &me, id).await,
        Err(ApiError::Conflict(_))
    ));
    let s = approve(&mut tx, &one, id).await.unwrap();
    assert_eq!(
        (s.header.status.as_str(), s.approvals.len()),
        ("submitted", 1)
    );
    assert!(s.header.decided_by.is_none());
    // The same person cannot give the second approval.
    let e = approve(&mut tx, &one, id).await;
    assert!(matches!(e, Err(ApiError::Conflict(_))), "{e:?}");
    let s = approve(&mut tx, &two, id).await.unwrap();
    assert_eq!(s.header.status, "approved");
    assert_eq!(s.header.decided_by, Some(second));
    assert_eq!(
        s.approvals
            .iter()
            .map(|a| (a.step_no, a.approved_by))
            .collect::<Vec<_>>(),
        vec![(1, w.approver), (2, second)]
    );

    // The database refuses a duplicate approver on its own, without relying on the code above.
    let dup = sqlx::query(
        "INSERT INTO purchase_requisition_approvals (tenant_id, requisition_id, step_no, approved_by)
         VALUES ($1, $2, 2, $3)",
    )
    .bind(w.tenant)
    .bind(id)
    .bind(w.approver)
    .execute(&mut *tx)
    .await;
    assert!(dup.is_err());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn changing_the_policy_leaves_a_waiting_requisition_alone(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let me = act(w.user);
    put_policy(&mut tx, &me, policy(Some("100"))).await.unwrap();
    let r = create_requisition(
        &mut tx,
        &me,
        RequisitionInput {
            estimated_amount: Some(d("500")),
            ..req(&w, vec![line(w.p1, "1")])
        },
    )
    .await
    .unwrap();
    submit(&mut tx, &me, r.header.id).await.unwrap();
    // Restoring the default does not lower what this one already needs.
    let p = put_policy(&mut tx, &me, policy(None)).await.unwrap();
    assert!(p.min_amount.is_none());
    let s = approve(&mut tx, &act(w.approver), r.header.id)
        .await
        .unwrap();
    assert_eq!(s.header.status, "submitted");
}
