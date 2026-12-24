//! Breaker attacks on approval state around workflows published late (PR B).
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

/// A requisition approved before the workflow was published must not read "not started" (the order fix covers only POs).
/// `atlas_workflow::timeline` is what the endpoint returns for requisitions and supplier invoices, unpatched.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_requisition_approved_before_the_workflow_is_not_shown_as_not_started(pool: PgPool) {
    let w = world(&pool, "brkreq").await;
    let r1 = approver_role(&pool, &w, "r1", "requisition.approve", w.approver).await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let id = requisitions::create_requisition(
        &mut tx,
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
    .id;
    requisitions::submit(&mut tx, &act(w.user), id)
        .await
        .unwrap();
    let r = requisitions::approve(&mut tx, &act(w.approver), id)
        .await
        .unwrap();
    assert_eq!(r.header.status, "approved");
    tx.commit().await.unwrap();
    publish(&pool, &w, "requisition", vec![step(r1)]).await;

    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let doc = requisitions::workflow_doc(&mut tx, id).await.unwrap();
    let t = atlas_workflow::timeline(&mut tx, &doc, w.approver, true)
        .await
        .unwrap();
    assert!(
        t.as_ref().is_none_or(|t| t.status != "not_started"),
        "an approved requisition shows a workflow that 'has not started'"
    );
}

/// A cancelled order that was half-approved under the workflow must not offer a step to act on.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_cancelled_half_approved_order_offers_no_action_in_its_timeline(pool: PgPool) {
    let w = world(&pool, "brkcancel").await;
    let boss: Uuid = sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', 'boss') RETURNING id",
    )
    .bind(w.tenant)
    .fetch_one(&pool)
    .await
    .unwrap();
    let r1 = approver_role(&pool, &w, "r1", "purchase_order.approve", w.approver).await;
    let r2 = approver_role(&pool, &w, "r2", "purchase_order.approve", boss).await;
    publish(&pool, &w, "purchase_order", vec![step(r1), step(r2)]).await;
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
    decide(&mut tx, &act(w.approver), id).await.unwrap();
    cancel(&mut tx, &act(w.user), id).await.unwrap();
    let doc = workflow_doc(&mut tx, id).await.unwrap();
    let t = atlas_workflow::timeline(&mut tx, &doc, boss, true)
        .await
        .unwrap()
        .unwrap();
    assert!(!t.can_act, "cancelled order: the boss is offered step 2");
    assert!(
        t.steps.iter().all(|s| s.state != "current"),
        "cancelled order: step 2 shows 'waiting now'"
    );
    // and the order itself still refuses
    assert!(matches!(
        decide(&mut tx, &act(boss), id).await,
        Err(ApiError::Conflict(_))
    ));
}

async fn mk(tx: &mut sqlx::PgConnection, w: &W) -> Uuid {
    create(tx, &act(w.user), input(w, vec![line(w.p1, "1", "100")]))
        .await
        .unwrap()
        .header
        .id
}

/// Order approved under the amount policy, workflow published later: nobody can approve again, trail kept after
/// a cancel, and a sent-back / resubmitted draft is governed by the workflow, not the old trail.
#[sqlx::test(migrations = "../../../database/migrations")]
async fn late_workflow_keeps_old_trail_and_governs_new_drafts(pool: PgPool) {
    let w = world(&pool, "brklate").await;
    let r1 = approver_role(&pool, &w, "r1", "purchase_order.approve", w.approver).await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let old = mk(&mut tx, &w).await;
    decide(&mut tx, &act(w.approver), old).await.unwrap();
    let sent = mk(&mut tx, &w).await;
    tx.commit().await.unwrap();
    publish(&pool, &w, "purchase_order", vec![step(r1)]).await;

    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    // Approved-before order: trail visible, nobody can act, a repeated approve is refused, cancel keeps the trail.
    let p = progress(&mut tx, old, w.approver, true).await.unwrap();
    assert_eq!(p.steps.len(), 1);
    assert_eq!(p.steps[0].decided_by, Some(w.approver));
    assert!(!p.can_act);
    assert!(matches!(
        decide(&mut tx, &act(w.approver), old).await,
        Err(ApiError::Conflict(_))
    ));
    cancel(&mut tx, &act(w.user), old).await.unwrap();
    let p = progress(&mut tx, old, w.approver, true).await.unwrap();
    assert_eq!(
        p.steps[0].decided_by,
        Some(w.approver),
        "trail after cancel"
    );

    // A draft under the new workflow: the creator is refused, the approver may act, send back then edit then approve.
    assert!(matches!(
        decide(&mut tx, &act(w.user), sent).await,
        Err(ApiError::Conflict(_))
    ));
    assert!(
        progress(&mut tx, sent, w.approver, true)
            .await
            .unwrap()
            .can_act
    );
    send_back(&mut tx, &act(w.approver), sent, "fix")
        .await
        .unwrap();
    let p = progress(&mut tx, sent, w.approver, true).await.unwrap();
    assert!(!p.can_act && p.sent_back.is_some());
    assert!(matches!(
        decide(&mut tx, &act(w.approver), sent).await,
        Err(ApiError::Conflict(_))
    ));
    update_draft(
        &mut tx,
        &act(w.user),
        sent,
        input(&w, vec![line(w.p1, "2", "100")]),
    )
    .await
    .unwrap();
    let p = progress(&mut tx, sent, w.approver, true).await.unwrap();
    assert!(p.can_act && p.sent_back.is_none());
    assert_eq!(p.steps[0].decided_by, None);
    assert_eq!(
        decide(&mut tx, &act(w.approver), sent)
            .await
            .unwrap()
            .header
            .status,
        "approved"
    );
    let p = progress(&mut tx, sent, w.approver, true).await.unwrap();
    assert_eq!(p.steps[0].decided_by, Some(w.approver));
}
