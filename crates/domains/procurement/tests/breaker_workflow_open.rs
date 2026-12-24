//! Breaker attacks on the `open` flag of the workflow timeline (requisitions, orders).
mod common;
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_procurement::requisitions::{self, RequisitionInput, RequisitionLineInput};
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

fn step(role: Uuid) -> WorkflowStepInput {
    WorkflowStepInput {
        name: None,
        min_amount: None,
        currency: None,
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

async fn req(tx: &mut sqlx::PgConnection, w: &W) -> Uuid {
    requisitions::create_requisition(
        tx,
        &act(w.user),
        RequisitionInput {
            warehouse_id: w.warehouse,
            needed_by: None,
            reason: Some("t".into()),
            estimated_amount: Some(d("10")),
            lines: vec![RequisitionLineInput {
                product_id: w.p1,
                quantity: d("1"),
                notes: None,
            }],
        },
    )
    .await
    .unwrap()
    .header
    .id
}

async fn tl(tx: &mut sqlx::PgConnection, id: Uuid, user: Uuid) -> Option<atlas_workflow::Timeline> {
    let doc = requisitions::workflow_doc(tx, id).await.unwrap();
    atlas_workflow::timeline(tx, &doc, user, true)
        .await
        .unwrap()
}

/// A DRAFT requisition cannot be approved (approve refuses unless 'submitted'), yet `open` counts draft as open: the
/// timeline offers the approver a current step and can_act = true, so the Approve button is shown and then fails.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_draft_requisition_offers_no_approve_step(pool: PgPool) {
    let w = world(&pool, "brkdraftreq").await;
    let r1 = approver_role(&pool, &w, "r1", "requisition.approve", w.approver).await;
    publish(&pool, &w, "requisition", vec![step(r1)]).await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let id = req(&mut tx, &w).await;
    // the domain refuses
    assert!(matches!(
        requisitions::approve(&mut tx, &act(w.approver), id).await,
        Err(ApiError::Conflict(_))
    ));
    let t = tl(&mut tx, id, w.approver).await.unwrap();
    assert!(
        !t.can_act,
        "draft requisition: approver is offered an action that is refused"
    );
    assert!(
        t.steps.iter().all(|s| s.state != "current"),
        "draft requisition: a step shows 'waiting now'"
    );
}

/// Submitted, then the workflow is published, then the approver acts: must stay visible and actionable end to end.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_submitted_requisition_gets_a_late_workflow_and_can_be_decided(pool: PgPool) {
    let w = world(&pool, "brklatereq").await;
    let r1 = approver_role(&pool, &w, "r1", "requisition.approve", w.approver).await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let id = req(&mut tx, &w).await;
    requisitions::submit(&mut tx, &act(w.user), id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    publish(&pool, &w, "requisition", vec![step(r1)]).await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let t = tl(&mut tx, id, w.approver).await.unwrap();
    assert!(t.can_act && t.steps.iter().any(|s| s.state == "current"));
    // the creator may not
    assert!(matches!(
        requisitions::approve(&mut tx, &act(w.user), id).await,
        Err(ApiError::Conflict(_))
    ));
    let r = requisitions::approve(&mut tx, &act(w.approver), id)
        .await
        .unwrap();
    assert_eq!(r.header.status, "approved");
    let t = tl(&mut tx, id, w.approver).await.unwrap();
    assert!(!t.can_act && t.status == "approved");
    assert!(matches!(
        requisitions::approve(&mut tx, &act(w.approver), id).await,
        Err(ApiError::Conflict(_))
    ));
}

/// A half-approved two-step requisition that is cancelled / rejected offers nothing and keeps its trail.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_cancelled_or_rejected_requisition_keeps_trail_and_offers_no_action(pool: PgPool) {
    let w = world(&pool, "brkreqclosed").await;
    let boss: Uuid = sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', 'boss') RETURNING id",
    )
    .bind(w.tenant)
    .fetch_one(&pool)
    .await
    .unwrap();
    let r1 = approver_role(&pool, &w, "r1", "requisition.approve", w.approver).await;
    let r2 = approver_role(&pool, &w, "r2", "requisition.approve", boss).await;
    publish(&pool, &w, "requisition", vec![step(r1), step(r2)]).await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    for how in ["cancel", "reject"] {
        let id = req(&mut tx, &w).await;
        requisitions::submit(&mut tx, &act(w.user), id)
            .await
            .unwrap();
        requisitions::approve(&mut tx, &act(w.approver), id)
            .await
            .unwrap();
        if how == "cancel" {
            requisitions::cancel(&mut tx, &act(w.user), id, false)
                .await
                .unwrap();
        } else {
            requisitions::reject(
                &mut tx,
                &act(boss),
                id,
                requisitions::Rejection {
                    reason: "no".into(),
                },
            )
            .await
            .unwrap();
        }
        let t = tl(&mut tx, id, boss).await.unwrap();
        assert!(!t.can_act, "{how}: boss is offered a step");
        assert!(
            t.steps.iter().all(|s| s.state != "current"),
            "{how}: current step"
        );
        assert!(!t.history.is_empty(), "{how}: trail lost");
        assert!(matches!(
            requisitions::approve(&mut tx, &act(boss), id).await,
            Err(ApiError::Conflict(_))
        ));
    }
}
