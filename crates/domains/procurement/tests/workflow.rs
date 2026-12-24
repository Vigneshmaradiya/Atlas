//! Orders and requisitions under an active workflow (ADR 0019). Without one, the other test files cover the old behaviour.
mod common;
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_procurement::approvals::*;
use atlas_procurement::requisitions::{self, RequisitionInput, RequisitionLineInput};
use atlas_procurement::*;
use atlas_workflow::{DefinitionInput, WorkflowStepInput};
use common::*;
use sqlx::PgPool;
use uuid::Uuid;

fn act(user: Uuid) -> Actor<'static> {
    Actor {
        user_id: user,
        request_id: "t",
    }
}

async fn approver_role(pool: &PgPool, w: &W, name: &str, perm: &str, holder: Uuid) -> Uuid {
    let id: Uuid =
        sqlx::query_scalar("INSERT INTO roles (tenant_id, name) VALUES ($1, $2) RETURNING id")
            .bind(w.tenant)
            .bind(name)
            .fetch_one(pool)
            .await
            .unwrap();
    sqlx::query(
        "INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, $3)",
    )
    .bind(w.tenant)
    .bind(id)
    .bind(perm)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES ($1, $2, $3)")
        .bind(w.tenant)
        .bind(holder)
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
    id
}

async fn user(pool: &PgPool, w: &W, name: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', $2) RETURNING id",
    )
    .bind(w.tenant)
    .bind(format!("{}-{name}", w.tenant))
    .fetch_one(pool)
    .await
    .unwrap()
}

fn step(role: Uuid, min: Option<&str>) -> WorkflowStepInput {
    WorkflowStepInput {
        name: None,
        min_amount: min.map(d),
        currency: min.map(|_| "INR".into()),
        company_id: None,
        warehouse_id: None,
        approver_kind: "role".into(),
        role_id: Some(role),
        user_id: None,
        mode: None,
    }
}

async fn publish(pool: &PgPool, w: &W, doc_type: &str, steps: Vec<WorkflowStepInput>) {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    atlas_workflow::publish(&mut tx, &act(w.user), doc_type, DefinitionInput { steps })
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn orders_follow_the_workflow_when_one_is_active(pool: PgPool) {
    let w = world(&pool, "wfpo").await;
    let boss = user(&pool, &w, "boss").await;
    let r1 = approver_role(&pool, &w, "r1", "purchase_order.approve", w.approver).await;
    let r2 = approver_role(&pool, &w, "r2", "purchase_order.approve", boss).await;
    publish(
        &pool,
        &w,
        "purchase_order",
        vec![step(r1, None), step(r2, Some("5000"))],
    )
    .await;
    let order = |qty: &'static str| async {
        let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
        let id = create(
            &mut tx,
            &act(w.user),
            input(&w, vec![line(w.p1, qty, "100")]),
        )
        .await
        .unwrap()
        .header
        .id;
        tx.commit().await.unwrap();
        id
    };
    let small = order("1").await;
    let big = order("60").await; // 6000 before tax

    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    // Only role r1 holders decide step 1: the boss is refused, the creator too.
    assert!(matches!(
        decide(&mut tx, &act(boss), big).await,
        Err(ApiError::Conflict(_))
    ));
    assert!(matches!(
        decide(&mut tx, &act(w.user), big).await,
        Err(ApiError::Conflict(_))
    ));
    assert_eq!(
        decide(&mut tx, &act(w.approver), small)
            .await
            .unwrap()
            .header
            .status,
        "approved"
    );
    let po = decide_with(&mut tx, &act(w.approver), big, Some("first look"))
        .await
        .unwrap();
    assert_eq!(
        po.header.status, "draft",
        "the big order still needs step 2"
    );
    // The inbox and progress come from the engine: now only the boss can act.
    let params = InboxParams {
        limit: Some(200),
        offset: None,
    };
    assert!(inbox(&mut tx, boss, &params)
        .await
        .unwrap()
        .items
        .iter()
        .any(|i| i.id == big));
    assert!(!inbox(&mut tx, w.approver, &params)
        .await
        .unwrap()
        .items
        .iter()
        .any(|i| i.id == big));
    let p = progress(&mut tx, big, boss, true).await.unwrap();
    assert!(p.can_act);
    assert_eq!(p.steps.len(), 2);
    assert_eq!(p.steps[0].decided_by, Some(w.approver));
    assert_eq!(
        decide(&mut tx, &act(boss), big)
            .await
            .unwrap()
            .header
            .status,
        "approved"
    );
    let doc = workflow_doc(&mut tx, big).await.unwrap();
    let t = atlas_workflow::timeline(&mut tx, &doc, boss, true)
        .await
        .unwrap()
        .unwrap();
    assert_eq!((t.status.as_str(), t.history.len()), ("approved", 2));
    assert_eq!(t.history[0].comment.as_deref(), Some("first look"));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn requisitions_follow_the_workflow_when_one_is_active(pool: PgPool) {
    let w = world(&pool, "wfreq").await;
    let boss = user(&pool, &w, "boss").await;
    let r1 = approver_role(&pool, &w, "r1", "requisition.approve", w.approver).await;
    let r2 = approver_role(&pool, &w, "r2", "requisition.approve", boss).await;
    publish(
        &pool,
        &w,
        "requisition",
        vec![step(r1, None), step(r2, Some("1000"))],
    )
    .await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let input = |estimate: &str| RequisitionInput {
        warehouse_id: w.warehouse,
        needed_by: None,
        reason: Some("test".into()),
        estimated_amount: Some(d(estimate)),
        lines: vec![RequisitionLineInput {
            product_id: w.p1,
            quantity: d("1"),
            notes: None,
        }],
    };
    let r = requisitions::create_requisition(&mut tx, &act(w.user), input("2500"))
        .await
        .unwrap();
    let id = r.header.id;
    requisitions::submit(&mut tx, &act(w.user), id)
        .await
        .unwrap();
    assert!(matches!(
        requisitions::approve(&mut tx, &act(boss), id).await,
        Err(ApiError::Conflict(_))
    ));
    let r = requisitions::approve_with(&mut tx, &act(w.approver), id, Some("ok"))
        .await
        .unwrap();
    assert_eq!(r.header.status, "submitted");
    let r = requisitions::approve(&mut tx, &act(boss), id)
        .await
        .unwrap();
    assert_eq!(r.header.status, "approved");
    let small = requisitions::create_requisition(&mut tx, &act(w.user), input("10"))
        .await
        .unwrap()
        .header
        .id;
    requisitions::submit(&mut tx, &act(w.user), small)
        .await
        .unwrap();
    let r = requisitions::approve(&mut tx, &act(w.approver), small)
        .await
        .unwrap();
    assert_eq!(
        r.header.status, "approved",
        "below the condition one step is enough"
    );
}

/// A workflow published after an order was approved under the amount policy must not hide that approval or show "not started".
#[sqlx::test(migrations = "../../../database/migrations")]
async fn an_order_approved_before_the_workflow_keeps_its_policy_trail(pool: PgPool) {
    let w = world(&pool, "wflate").await;
    let r1 = approver_role(&pool, &w, "r1", "purchase_order.approve", w.approver).await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let id = create(
        &mut tx,
        &act(w.user),
        input(&w, vec![line(w.p1, "1", "100")]),
    )
    .await
    .unwrap()
    .header
    .id;
    assert_eq!(
        decide(&mut tx, &act(w.approver), id)
            .await
            .unwrap()
            .header
            .status,
        "approved"
    );
    tx.commit().await.unwrap();
    publish(&pool, &w, "purchase_order", vec![step(r1, None)]).await;

    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let p = progress(&mut tx, id, w.approver, true).await.unwrap();
    assert_eq!(p.steps.len(), 1);
    assert_eq!(
        p.steps[0].decided_by,
        Some(w.approver),
        "decided, not waiting on the new workflow"
    );
    assert!(!p.can_act);
    let s = signers(&mut tx, id).await.unwrap();
    assert_eq!(
        s.authorised.len(),
        1,
        "the printed order still names who authorised it"
    );
    let doc = workflow_doc(&mut tx, id).await.unwrap();
    assert!(
        atlas_workflow::timeline(&mut tx, &doc, w.approver, true)
            .await
            .unwrap()
            .is_none(),
        "no \"not started\" timeline for an order decided before the workflow"
    );
}
