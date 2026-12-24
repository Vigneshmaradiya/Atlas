use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_workflow::*;
use rust_decimal::Decimal;
use sqlx::PgPool;
use std::str::FromStr;
use uuid::Uuid;

const PO: &str = "purchase_order";

struct W {
    tenant: Uuid,
    creator: Uuid,
    a: Uuid,
    b: Uuid,
    role_a: Uuid,
    role_b: Uuid,
}

fn d(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

fn act(u: Uuid) -> Actor<'static> {
    Actor {
        user_id: u,
        request_id: "t",
    }
}

async fn user(pool: &PgPool, tenant: Uuid, name: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', $2) RETURNING id",
    )
    .bind(tenant)
    .bind(format!("{tenant}-{name}"))
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A role granting `purchase_order.approve`, held by `holders`.
async fn role(pool: &PgPool, tenant: Uuid, name: &str, holders: &[Uuid]) -> Uuid {
    let id: Uuid =
        sqlx::query_scalar("INSERT INTO roles (tenant_id, name) VALUES ($1, $2) RETURNING id")
            .bind(tenant)
            .bind(name)
            .fetch_one(pool)
            .await
            .unwrap();
    sqlx::query("INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, 'purchase_order.approve')")
        .bind(tenant)
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    for h in holders {
        sqlx::query("INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES ($1, $2, $3)")
            .bind(tenant)
            .bind(h)
            .bind(id)
            .execute(pool)
            .await
            .unwrap();
    }
    id
}

async fn world(pool: &PgPool, name: &str) -> W {
    let tenant: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap();
    let creator = user(pool, tenant, "creator").await;
    let a = user(pool, tenant, "a").await;
    let b = user(pool, tenant, "b").await;
    let role_a = role(pool, tenant, "role-a", &[a, creator]).await;
    let role_b = role(pool, tenant, "role-b", &[b]).await;
    W {
        tenant,
        creator,
        a,
        b,
        role_a,
        role_b,
    }
}

fn role_step(role: Uuid, min: Option<&str>) -> WorkflowStepInput {
    WorkflowStepInput {
        name: None,
        min_amount: min.map(d),
        currency: min.map(|_| "INR".to_string()),
        company_id: None,
        warehouse_id: None,
        approver_kind: "role".into(),
        role_id: Some(role),
        user_id: None,
        mode: None,
    }
}

fn doc(w: &W, id: Uuid, amount: &str) -> Doc<'static> {
    Doc {
        doc_type: PO,
        id,
        creator: w.creator,
        open: true,
        settled: false,
        ctx: Ctx {
            amount: Some(d(amount)),
            currency: Some("INR".into()),
            company_id: None,
            warehouse_id: None,
        },
    }
}

async fn publish_two_steps(pool: &PgPool, w: &W) {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    publish(
        &mut tx,
        &act(w.creator),
        PO,
        DefinitionInput {
            steps: vec![
                role_step(w.role_a, None),
                role_step(w.role_b, Some("10000")),
            ],
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn conditions_match_by_amount_and_fail_closed(pool: PgPool) {
    let w = world(&pool, "cond").await;
    publish_two_steps(&pool, &w).await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let applies_of = |e: &Explain| e.steps.iter().map(|s| s.applies).collect::<Vec<_>>();
    let ex = |amount: Option<&str>, currency: &str| ExplainInput {
        amount: amount.map(d),
        currency: Some(currency.into()),
        company_id: None,
        warehouse_id: None,
    };
    assert_eq!(
        applies_of(
            &explain(&mut tx, PO, ex(Some("9999.99"), "INR"))
                .await
                .unwrap()
        ),
        [true, false]
    );
    assert_eq!(
        applies_of(
            &explain(&mut tx, PO, ex(Some("10000"), "INR"))
                .await
                .unwrap()
        ),
        [true, true]
    );
    // Another currency, or an unknown amount, never skips a step.
    assert_eq!(
        applies_of(&explain(&mut tx, PO, ex(Some("1"), "USD")).await.unwrap()),
        [true, true]
    );
    assert_eq!(
        applies_of(&explain(&mut tx, PO, ex(None, "INR")).await.unwrap()),
        [true, true]
    );
    let e = explain(&mut tx, PO, ex(Some("10000"), "INR"))
        .await
        .unwrap();
    assert_eq!(e.steps[1].eligible, 1);
    // A type with no workflow explains as inactive.
    assert!(
        !explain(&mut tx, "requisition", ex(Some("1"), "INR"))
            .await
            .unwrap()
            .active
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn steps_run_in_order_and_creator_never_decides(pool: PgPool) {
    let w = world(&pool, "order").await;
    publish_two_steps(&pool, &w).await;
    let id = Uuid::new_v4();
    let big = doc(&w, id, "20000");
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    // The creator holds role A and still cannot decide.
    let e = decide(&mut tx, &act(w.creator), &big, true, None)
        .await
        .unwrap_err();
    assert!(matches!(e, ApiError::Conflict(m) if m.contains("segregation")));
    // b holds only role B: step 1 is not theirs.
    assert!(matches!(
        decide(&mut tx, &act(w.b), &big, true, None).await,
        Err(ApiError::Conflict(_))
    ));
    assert_eq!(
        decide(&mut tx, &act(w.a), &big, true, Some("looks fine"))
            .await
            .unwrap(),
        Outcome::Pending
    );
    // a cannot decide the second step as well.
    assert!(matches!(
        decide(&mut tx, &act(w.a), &big, true, None).await,
        Err(ApiError::Conflict(_))
    ));
    assert!(!is_approved(&mut tx, PO, id).await.unwrap());
    assert_eq!(
        decide(&mut tx, &act(w.b), &big, true, None).await.unwrap(),
        Outcome::Approved
    );
    assert!(is_approved(&mut tx, PO, id).await.unwrap());
    let t = timeline(&mut tx, &big, w.b, true).await.unwrap().unwrap();
    assert_eq!(t.status, "approved");
    assert_eq!(t.history.len(), 2);
    assert_eq!(t.history[0].comment.as_deref(), Some("looks fine"));
    assert!(t.steps.iter().all(|s| s.state == "done"));
    // A small order needs step 1 only.
    let small = doc(&w, Uuid::new_v4(), "50");
    assert_eq!(
        decide(&mut tx, &act(w.a), &small, true, None)
            .await
            .unwrap(),
        Outcome::Approved
    );
    tx.commit().await.unwrap();
    // Decisions are history: the app role cannot rewrite or remove them.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(sqlx::query("DELETE FROM workflow_decisions")
        .execute(&mut *tx)
        .await
        .is_err());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn running_instance_keeps_its_version(pool: PgPool) {
    let w = world(&pool, "version").await;
    publish_two_steps(&pool, &w).await;
    let id = Uuid::new_v4();
    let running = doc(&w, id, "20000");
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert_eq!(
        decide(&mut tx, &act(w.a), &running, true, None)
            .await
            .unwrap(),
        Outcome::Pending
    );
    // Version 2: one step, role B only.
    let v2 = publish(
        &mut tx,
        &act(w.creator),
        PO,
        DefinitionInput {
            steps: vec![role_step(w.role_b, None)],
        },
    )
    .await
    .unwrap();
    assert_eq!(v2.version, 2);
    let all = list(&mut tx).await.unwrap();
    assert_eq!(all.iter().filter(|v| v.status == "active").count(), 1);
    // The running order still needs its second step under version 1.
    let ev = evaluate(&mut tx, &running).await.unwrap().unwrap();
    assert_eq!(ev.version, 1);
    assert_eq!(ev.next().unwrap().step_no, 2);
    // A new order starts under version 2, where role A is not an approver.
    let fresh = doc(&w, Uuid::new_v4(), "20000");
    assert!(matches!(
        decide(&mut tx, &act(w.a), &fresh, true, None).await,
        Err(ApiError::Conflict(_))
    ));
    assert_eq!(evaluate(&mut tx, &fresh).await.unwrap().unwrap().version, 2);
    assert_eq!(
        decide(&mut tx, &act(w.b), &running, true, None)
            .await
            .unwrap(),
        Outcome::Approved
    );
    // Switching the workflow off leaves the finished instance readable.
    deactivate(&mut tx, &act(w.creator), PO).await.unwrap();
    assert!(timeline(&mut tx, &running, w.a, true)
        .await
        .unwrap()
        .is_some());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn no_workflow_means_no_engine(pool: PgPool) {
    let w = world(&pool, "none").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let d1 = doc(&w, Uuid::new_v4(), "99999");
    assert!(evaluate(&mut tx, &d1).await.unwrap().is_none());
    assert!(!governs(&mut tx, &d1).await.unwrap());
    assert!(timeline(&mut tx, &d1, w.a, true).await.unwrap().is_none());
    assert!(matches!(
        decide(&mut tx, &act(w.a), &d1, true, None).await,
        Err(ApiError::Conflict(_))
    ));
    // Switched off after being on: back to no engine for new documents.
    publish(
        &mut tx,
        &act(w.creator),
        PO,
        DefinitionInput {
            steps: vec![role_step(w.role_a, None)],
        },
    )
    .await
    .unwrap();
    assert!(governs(&mut tx, &d1).await.unwrap());
    deactivate(&mut tx, &act(w.creator), PO).await.unwrap();
    assert!(!governs(&mut tx, &d1).await.unwrap());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn all_mode_needs_every_holder_but_the_creator(pool: PgPool) {
    let w = world(&pool, "all").await;
    let c = user(&pool, w.tenant, "c").await;
    sqlx::query("INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES ($1, $2, $3)")
        .bind(w.tenant)
        .bind(c)
        .bind(w.role_a)
        .execute(&pool)
        .await
        .unwrap();
    let mut step = role_step(w.role_a, None);
    step.mode = Some("all".into());
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    publish(
        &mut tx,
        &act(w.creator),
        PO,
        DefinitionInput { steps: vec![step] },
    )
    .await
    .unwrap();
    let dd = doc(&w, Uuid::new_v4(), "1");
    assert_eq!(
        decide(&mut tx, &act(w.a), &dd, true, None).await.unwrap(),
        Outcome::Pending
    );
    assert_eq!(
        decide(&mut tx, &act(c), &dd, true, None).await.unwrap(),
        Outcome::Approved
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn rejection_closes_and_edit_voids(pool: PgPool) {
    let w = world(&pool, "reject").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    publish(
        &mut tx,
        &act(w.creator),
        PO,
        DefinitionInput {
            steps: vec![role_step(w.role_a, None)],
        },
    )
    .await
    .unwrap();
    let dd = doc(&w, Uuid::new_v4(), "1");
    assert_eq!(
        decide(&mut tx, &act(w.a), &dd, false, Some("no"))
            .await
            .unwrap(),
        Outcome::Rejected
    );
    assert!(!is_approved(&mut tx, PO, dd.id).await.unwrap());
    let other = doc(&w, Uuid::new_v4(), "1");
    decide(&mut tx, &act(w.a), &other, true, None)
        .await
        .unwrap();
    void(&mut tx, &act(w.a), PO, other.id).await.unwrap();
    assert!(!is_approved(&mut tx, PO, other.id).await.unwrap());
    // The next decision starts a fresh instance.
    assert_eq!(
        decide(&mut tx, &act(w.a), &other, true, None)
            .await
            .unwrap(),
        Outcome::Approved
    );
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM workflow_decisions")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 3);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn publish_validates_and_tenants_are_isolated(pool: PgPool) {
    let w = world(&pool, "val").await;
    let other = world(&pool, "val2").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let cond_first = DefinitionInput {
        steps: vec![role_step(w.role_a, Some("5"))],
    };
    assert!(matches!(
        publish(&mut tx, &act(w.creator), PO, cond_first).await,
        Err(ApiError::Validation(_))
    ));
    assert!(matches!(
        publish(
            &mut tx,
            &act(w.creator),
            PO,
            DefinitionInput { steps: vec![] }
        )
        .await,
        Err(ApiError::Validation(_))
    ));
    // A role of another tenant, or one that cannot approve this type, is refused.
    let foreign = DefinitionInput {
        steps: vec![role_step(other.role_a, None)],
    };
    assert!(matches!(
        publish(&mut tx, &act(w.creator), PO, foreign).await,
        Err(ApiError::Validation(_))
    ));
    let wrong_type = DefinitionInput {
        steps: vec![role_step(w.role_a, None)],
    };
    assert!(matches!(
        publish(&mut tx, &act(w.creator), "requisition", wrong_type).await,
        Err(ApiError::Validation(_))
    ));
    publish(
        &mut tx,
        &act(w.creator),
        PO,
        DefinitionInput {
            steps: vec![role_step(w.role_a, None)],
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // The other tenant sees none of it, and its documents are not governed.
    let mut tx = begin_tenant(&pool, other.tenant).await.unwrap();
    assert!(list(&mut tx).await.unwrap().is_empty());
    assert!(!governs(&mut tx, &doc(&other, Uuid::new_v4(), "1"))
        .await
        .unwrap());
}
