mod common;
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_procurement::approvals::*;
use atlas_procurement::*;
use common::*;
use sqlx::PgPool;
use uuid::Uuid;

fn act(user: Uuid) -> Actor<'static> {
    Actor {
        user_id: user,
        request_id: "t",
    }
}

async fn user(pool: &PgPool, w: &W, name: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', $2) RETURNING id",
    )
    .bind(w.tenant)
    .bind(name)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// A role that can approve (or, with `approve = false`, only read orders), optionally held by `holder`.
async fn role(pool: &PgPool, w: &W, name: &str, approve: bool, holder: Option<Uuid>) -> Uuid {
    let id: Uuid =
        sqlx::query_scalar("INSERT INTO roles (tenant_id, name) VALUES ($1, $2) RETURNING id")
            .bind(w.tenant)
            .bind(name)
            .fetch_one(pool)
            .await
            .unwrap();
    let code = if approve {
        "purchase_order.approve"
    } else {
        "purchase_order.read"
    };
    sqlx::query(
        "INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, $3)",
    )
    .bind(w.tenant)
    .bind(id)
    .bind(code)
    .execute(pool)
    .await
    .unwrap();
    if let Some(u) = holder {
        sqlx::query("INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES ($1, $2, $3)")
            .bind(w.tenant)
            .bind(u)
            .bind(id)
            .execute(pool)
            .await
            .unwrap();
    }
    id
}

fn policy(finance: Uuid) -> PolicyInput {
    PolicyInput {
        currency: "INR".into(),
        steps: vec![
            StepInput {
                min_amount: d("0"),
                role_id: None,
            },
            StepInput {
                min_amount: d("1000"),
                role_id: Some(finance),
            },
        ],
    }
}

/// An order of `qty` x 100 INR, created by `w.user`, committed. Returns its id.
async fn order(pool: &PgPool, w: &W, qty: &str, currency: Option<&str>) -> Uuid {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let mut i = input(w, vec![line(w.p1, qty, "100")]);
    i.currency = currency.map(Into::into);
    i.exchange_rate = currency.map(|_| "2".parse().unwrap());
    let id = create(&mut tx, &actor(w), i).await.unwrap().header.id;
    tx.commit().await.unwrap();
    id
}

async fn set_policy(pool: &PgPool, w: &W, p: PolicyInput) {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    put_policy(&mut tx, &actor(w), p).await.unwrap();
    tx.commit().await.unwrap();
}

/// Runs `approve` as `who` in its own transaction; commits only on success, like the API.
async fn try_approve(pool: &PgPool, w: &W, who: Uuid, id: Uuid) -> Result<PurchaseOrder, ApiError> {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let r = approve(&mut tx, &act(who), id).await;
    if r.is_ok() {
        tx.commit().await.unwrap();
    }
    r
}

async fn in_inbox(pool: &PgPool, w: &W, who: Uuid, id: Uuid) -> bool {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let page = InboxParams {
        limit: Some(200),
        offset: None,
    };
    let items = inbox(&mut tx, who, &page).await.unwrap().items;
    items.iter().any(|i| i.id == id)
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn default_policy_is_one_step_by_anyone_but_the_creator(pool: PgPool) {
    let w = world(&pool, "A").await;
    let id = order(&pool, &w, "1", None).await;
    assert!(
        !in_inbox(&pool, &w, w.user, id).await,
        "the creator never sees their own order"
    );
    assert!(in_inbox(&pool, &w, w.approver, id).await);
    let err = try_approve(&pool, &w, w.user, id).await.unwrap_err();
    assert!(
        matches!(&err, ApiError::Conflict(m) if m.contains("segregation")),
        "{err:?}"
    );
    let po = try_approve(&pool, &w, w.approver, id).await.unwrap();
    assert_eq!(
        (po.header.status.as_str(), po.header.approved_by),
        ("approved", Some(w.approver))
    );
    assert!(!in_inbox(&pool, &w, w.approver, id).await);
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(get_policy(&mut tx).await.unwrap().is_default);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn two_steps_over_the_threshold_and_one_below(pool: PgPool) {
    let w = world(&pool, "A").await;
    let plain = user(&pool, &w, "plain").await;
    let boss = user(&pool, &w, "boss").await;
    let finance = role(&pool, &w, "finance", true, Some(boss)).await;
    set_policy(&pool, &w, policy(finance)).await;

    // Below the threshold: the first step is the only one.
    let small = order(&pool, &w, "5", None).await; // 500
    assert_eq!(
        try_approve(&pool, &w, w.approver, small)
            .await
            .unwrap()
            .header
            .status,
        "approved"
    );

    // Over it: two steps, second by the finance role.
    let big = order(&pool, &w, "50", None).await; // 5000
    assert!(matches!(
        try_approve(&pool, &w, w.user, big).await,
        Err(ApiError::Conflict(_))
    ));
    let po = try_approve(&pool, &w, w.approver, big).await.unwrap();
    assert_eq!(
        (po.header.status.as_str(), po.header.approved_by),
        ("draft", None)
    );
    // The same person cannot decide a second step, and someone without the role cannot either.
    let again = try_approve(&pool, &w, w.approver, big).await.unwrap_err();
    assert!(
        matches!(&again, ApiError::Conflict(m) if m.contains("already")),
        "{again:?}"
    );
    let wrong = try_approve(&pool, &w, plain, big).await.unwrap_err();
    assert!(
        matches!(&wrong, ApiError::Conflict(m) if m.contains("finance")),
        "{wrong:?}"
    );
    // The inbox agrees with approve: only the finance holder sees it now.
    assert!(!in_inbox(&pool, &w, w.approver, big).await);
    assert!(!in_inbox(&pool, &w, plain, big).await);
    assert!(in_inbox(&pool, &w, boss, big).await);
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let p = progress(&mut tx, big, boss, true).await.unwrap();
    assert!(p.can_act);
    assert_eq!(p.steps.len(), 2);
    assert_eq!(p.steps[0].decided_by, Some(w.approver));
    assert_eq!(p.steps[1].decided_by, None);
    drop(tx);
    let po = try_approve(&pool, &w, boss, big).await.unwrap();
    assert_eq!(
        (po.header.status.as_str(), po.header.approved_by),
        ("approved", Some(boss))
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn an_order_in_another_currency_fails_closed(pool: PgPool) {
    let w = world(&pool, "A").await;
    let boss = user(&pool, &w, "boss").await;
    let finance = role(&pool, &w, "finance", true, Some(boss)).await;
    set_policy(&pool, &w, policy(finance)).await;
    let usd = order(&pool, &w, "1", Some("USD")).await; // 100 USD would be under 1000 INR
    let po = try_approve(&pool, &w, w.approver, usd).await.unwrap();
    assert_eq!(
        po.header.status, "draft",
        "every step applies when the currency differs"
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn editing_a_draft_clears_its_approvals(pool: PgPool) {
    let w = world(&pool, "A").await;
    let boss = user(&pool, &w, "boss").await;
    let finance = role(&pool, &w, "finance", true, Some(boss)).await;
    set_policy(&pool, &w, policy(finance)).await;
    let id = order(&pool, &w, "50", None).await;
    try_approve(&pool, &w, w.approver, id).await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    update_draft(
        &mut tx,
        &actor(&w),
        id,
        input(&w, vec![line(w.p1, "500", "100")]),
    )
    .await
    .unwrap();
    let left: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM purchase_order_approvals WHERE purchase_order_id = $1",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'purchase_order.approvals_cleared'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!((left, audited), (0, 1));
    tx.commit().await.unwrap();
    assert!(
        in_inbox(&pool, &w, w.approver, id).await,
        "the first step is open again"
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn two_approvers_racing_for_one_step_one_wins(pool: PgPool) {
    let w = world(&pool, "A").await;
    let other = user(&pool, &w, "other").await;
    let id = order(&pool, &w, "1", None).await;
    let run = |who: Uuid| {
        let (pool, tenant) = (pool.clone(), w.tenant);
        tokio::spawn(async move {
            let mut tx = begin_tenant(&pool, tenant).await.unwrap();
            let r = approve(&mut tx, &act(who), id).await.map(|_| ());
            if r.is_ok() {
                tx.commit().await.unwrap();
            }
            r
        })
    };
    let (a, b) = (run(w.approver), run(other));
    let results = [a.await.unwrap(), b.await.unwrap()];
    assert_eq!(
        results.iter().filter(|r| r.is_ok()).count(),
        1,
        "{results:?}"
    );
    assert!(results
        .iter()
        .any(|r| matches!(r, Err(ApiError::Conflict(_)))));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn policies_are_validated_audited_and_private_to_the_tenant(pool: PgPool) {
    let (w, other) = (world(&pool, "A").await, world(&pool, "B").await);
    let reader = role(&pool, &w, "reader", false, None).await;
    let finance = role(&pool, &w, "finance", true, None).await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let step = |min: &str, role_id| StepInput {
        min_amount: d(min),
        role_id,
    };
    let put = |steps| PolicyInput {
        currency: "INR".into(),
        steps,
    };
    for bad in [
        put(vec![step("10", None)]), // first step must apply to everything
        put(vec![step("0", None), step("500", None), step("100", None)]), // thresholds may not drop
        put(vec![step("0", Some(reader))]), // role cannot approve
        put(vec![step("0.001", None)]), // more than two decimals
    ] {
        assert!(matches!(
            put_policy(&mut tx, &actor(&w), bad).await,
            Err(ApiError::Validation(_))
        ));
    }
    let view = put_policy(&mut tx, &actor(&w), policy(finance))
        .await
        .unwrap();
    assert_eq!((view.is_default, view.steps.len()), (false, 2));
    assert_eq!(view.steps[1].role_name.as_deref(), Some("finance"));
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'approval_policy.updated'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(audited, 1);
    tx.commit().await.unwrap();

    let mut tx = begin_tenant(&pool, other.tenant).await.unwrap();
    assert!(
        get_policy(&mut tx).await.unwrap().is_default,
        "another tenant's policy is invisible"
    );
    drop(tx);

    // An empty list restores the default.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let view = put_policy(&mut tx, &actor(&w), put(vec![])).await.unwrap();
    assert!(view.is_default);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn orders_the_caller_cannot_decide_never_crowd_out_ones_they_can(pool: PgPool) {
    let w = world(&pool, "A").await;
    let boss = user(&pool, &w, "boss").await;
    let finance = role(&pool, &w, "finance", true, Some(boss)).await;
    set_policy(&pool, &w, policy(finance)).await;
    // Five older orders where the approver already decided step 1 and step 2 is gated to finance.
    for _ in 0..5 {
        let id = order(&pool, &w, "50", None).await;
        try_approve(&pool, &w, w.approver, id).await.unwrap();
    }
    let newer = order(&pool, &w, "50", None).await;
    let page = |limit| InboxParams {
        limit: Some(limit),
        offset: None,
    };
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    // Page size 3 is smaller than the five ineligible orders; the one they can decide still shows, and total is exact.
    let mine = inbox(&mut tx, w.approver, &page(3)).await.unwrap();
    assert_eq!(
        (mine.total, mine.items.len(), mine.items[0].id),
        (1, 1, newer)
    );
    // The finance holder can decide the five at step 2 and the newer one at step 1: six, paged.
    let theirs = inbox(&mut tx, boss, &page(3)).await.unwrap();
    assert_eq!((theirs.total, theirs.items.len()), (6, 3));
    let rest = inbox(
        &mut tx,
        boss,
        &InboxParams {
            limit: Some(3),
            offset: Some(3),
        },
    )
    .await
    .unwrap();
    assert_eq!(rest.items.len(), 3);
    assert!(matches!(
        inbox(&mut tx, boss, &page(0)).await,
        Err(ApiError::Validation(_))
    ));
}

/// Runs `send_back` as `who` in its own transaction; commits only on success, like the API.
async fn try_send_back(
    pool: &PgPool,
    w: &W,
    who: Uuid,
    id: Uuid,
    reason: &str,
) -> Result<PurchaseOrder, ApiError> {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let r = send_back(&mut tx, &act(who), id, reason).await;
    if r.is_ok() {
        tx.commit().await.unwrap();
    }
    r
}

async fn sent_back_state(pool: &PgPool, w: &W, who: Uuid, id: Uuid) -> Option<SentBack> {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    progress(&mut tx, id, who, true).await.unwrap().sent_back
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn sending_back_clears_decisions_blocks_approval_until_the_creator_edits(pool: PgPool) {
    let w = world(&pool, "A").await;
    let boss = user(&pool, &w, "boss").await;
    let finance = role(&pool, &w, "finance", true, Some(boss)).await;
    set_policy(&pool, &w, policy(finance)).await;
    let id = order(&pool, &w, "50", None).await;
    try_approve(&pool, &w, w.approver, id).await.unwrap();

    // A reason is required, the creator cannot send their own order back, and a step needs its role.
    for blank in ["", "   "] {
        let e = try_send_back(&pool, &w, boss, id, blank).await.unwrap_err();
        assert!(matches!(e, ApiError::Validation(_)), "{e:?}");
    }
    let too_long = "x".repeat(501);
    assert!(matches!(
        try_send_back(&pool, &w, boss, id, &too_long).await,
        Err(ApiError::Validation(_))
    ));
    assert!(matches!(
        try_send_back(&pool, &w, w.user, id, "no").await,
        Err(ApiError::Conflict(m)) if m.contains("segregation")
    ));
    assert!(
        matches!(
            try_send_back(&pool, &w, w.approver, id, "no").await,
            Err(ApiError::Conflict(_))
        ),
        "the first approver already decided a step"
    );

    // The finance approver sends it back: still a draft, decisions cleared, reason recorded, audited.
    let po = try_send_back(&pool, &w, boss, id, "  Price too high  ")
        .await
        .unwrap();
    assert_eq!(po.header.status, "draft");
    let sb = sent_back_state(&pool, &w, w.user, id).await.unwrap();
    assert_eq!((sb.by, sb.reason.as_str()), (boss, "Price too high"));
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let decisions: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM purchase_order_approvals WHERE purchase_order_id = $1",
    )
    .bind(id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'purchase_order.sent_back'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!((decisions, audited), (0, 1));
    drop(tx);

    // Waiting for the creator: in nobody's inbox, approve and a second send back are refused.
    assert!(!in_inbox(&pool, &w, w.approver, id).await);
    assert!(!in_inbox(&pool, &w, boss, id).await);
    assert!(matches!(
        try_approve(&pool, &w, w.approver, id).await,
        Err(ApiError::Conflict(m)) if m.contains("sent back")
    ));
    assert!(matches!(
        try_send_back(&pool, &w, w.approver, id, "again").await,
        Err(ApiError::Conflict(m)) if m.contains("already sent back")
    ));

    // Any edit puts it back at step 1; the old return stays as history but no longer blocks.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    update_draft(
        &mut tx,
        &actor(&w),
        id,
        input(&w, vec![line(w.p1, "40", "100")]),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(sent_back_state(&pool, &w, w.user, id).await.is_none());
    assert!(in_inbox(&pool, &w, w.approver, id).await);
    let history: i64 = sqlx::query_scalar("SELECT count(*) FROM purchase_order_returns")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(history, 1);

    // Once approved, an order can no longer be sent back.
    try_approve(&pool, &w, w.approver, id).await.unwrap();
    try_approve(&pool, &w, boss, id).await.unwrap();
    assert!(matches!(
        try_send_back(&pool, &w, boss, id, "late").await,
        Err(ApiError::Conflict(m)) if m.contains("cannot be sent back")
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn final_approval_tells_other_systems_through_the_outbox(pool: PgPool) {
    let w = world(&pool, "A").await;
    let id = order(&pool, &w, "1", None).await;
    let count = || async {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM outbox_events WHERE event_type = 'purchase_order.approved' AND aggregate_id = $1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap()
    };
    assert_eq!(count().await, 0);
    let po = try_approve(&pool, &w, w.approver, id).await.unwrap();
    assert_eq!(count().await, 1);
    let payload: serde_json::Value = sqlx::query_scalar("SELECT payload FROM outbox_events WHERE aggregate_id = $1 AND event_type = 'purchase_order.approved'")
        .bind(id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(payload["number"], po.header.number);
}
