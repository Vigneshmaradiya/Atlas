mod common;
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_procurement::requisitions::{
    create_requisition, reject, submit, Rejection, RequisitionInput, RequisitionLineInput,
};
use atlas_procurement::*;
use common::*;
use sqlx::PgPool;
use uuid::Uuid;

fn act(id: Uuid) -> Actor<'static> {
    Actor {
        user_id: id,
        request_id: "t",
    }
}

/// Gives `user` a new role holding `code`.
async fn grant(pool: &PgPool, w: &W, user: Uuid, code: &str) {
    let role: Uuid =
        sqlx::query_scalar("INSERT INTO roles (tenant_id, name) VALUES ($1, $2) RETURNING id")
            .bind(w.tenant)
            .bind(format!("r-{}", Uuid::new_v4()))
            .fetch_one(pool)
            .await
            .unwrap();
    sqlx::query(
        "INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, $3)",
    )
    .bind(w.tenant)
    .bind(role)
    .bind(code)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES ($1, $2, $3)")
        .bind(w.tenant)
        .bind(user)
        .bind(role)
        .execute(pool)
        .await
        .unwrap();
}

/// (kind, title) of the user's notifications, oldest first.
async fn inbox_of(pool: &PgPool, user: Uuid) -> Vec<(String, String)> {
    sqlx::query_as(
        "SELECT kind, title FROM notifications WHERE user_id = $1 ORDER BY created_at, id",
    )
    .bind(user)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn an_order_notifies_its_approvers_in_its_own_transaction_and_the_creator_when_approved(
    pool: PgPool,
) {
    let w = world(&pool, "A").await;
    grant(&pool, &w, w.approver, "purchase_order.approve").await;
    // The creator may approve in general but never their own order: no notification for them.
    grant(&pool, &w, w.user, "purchase_order.approve").await;

    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    create(&mut tx, &actor(&w), input(&w, vec![line(w.p1, "1", "10")]))
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert!(inbox_of(&pool, w.approver).await.is_empty());

    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let po = create(&mut tx, &actor(&w), input(&w, vec![line(w.p1, "1", "10")]))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let got = inbox_of(&pool, w.approver).await;
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].0, "approval_requested");
    assert!(got[0].1.contains(&po.header.number));
    assert!(inbox_of(&pool, w.user).await.is_empty());

    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    approve(&mut tx, &approver(&w), po.header.id).await.unwrap();
    tx.commit().await.unwrap();
    let mine = inbox_of(&pool, w.user).await;
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].0, "document_approved");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn sending_back_tells_the_creator_and_an_edit_tells_the_approvers_again(pool: PgPool) {
    let w = world(&pool, "A").await;
    grant(&pool, &w, w.approver, "purchase_order.approve").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let po = create(&mut tx, &actor(&w), input(&w, vec![line(w.p1, "1", "10")]))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // Separate transactions: "sent back" is judged by timestamps, which are fixed within one transaction.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    atlas_procurement::approvals::send_back(&mut tx, &approver(&w), po.header.id, "price?")
        .await
        .unwrap();
    let kinds: Vec<String> = inbox_of_tx(&mut tx, w.user).await;
    assert_eq!(kinds, ["document_rejected"]);
    tx.commit().await.unwrap();

    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    update_draft(
        &mut tx,
        &actor(&w),
        po.header.id,
        input(&w, vec![line(w.p1, "2", "10")]),
    )
    .await
    .unwrap();
    assert_eq!(
        inbox_of_tx(&mut tx, w.approver).await,
        ["approval_requested", "approval_requested"]
    );
    tx.commit().await.unwrap();
}

async fn inbox_of_tx(c: &mut sqlx::PgConnection, user: Uuid) -> Vec<String> {
    sqlx::query_scalar("SELECT kind FROM notifications WHERE user_id = $1 ORDER BY created_at, id")
        .bind(user)
        .fetch_all(c)
        .await
        .unwrap()
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn requisitions_notify_approvers_on_submit_and_the_creator_on_the_decision(pool: PgPool) {
    let w = world(&pool, "A").await;
    grant(&pool, &w, w.approver, "requisition.approve").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = create_requisition(
        &mut tx,
        &act(w.user),
        RequisitionInput {
            warehouse_id: w.warehouse,
            needed_by: None,
            reason: None,
            estimated_amount: None,
            lines: vec![RequisitionLineInput {
                product_id: w.p1,
                quantity: d("3"),
                notes: None,
            }],
        },
    )
    .await
    .unwrap();
    submit(&mut tx, &act(w.user), r.header.id).await.unwrap();
    assert_eq!(
        inbox_of_tx(&mut tx, w.approver).await,
        ["approval_requested"]
    );
    reject(
        &mut tx,
        &act(w.approver),
        r.header.id,
        Rejection {
            reason: "no budget".into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(inbox_of_tx(&mut tx, w.user).await, ["document_rejected"]);
    tx.commit().await.unwrap();
}
