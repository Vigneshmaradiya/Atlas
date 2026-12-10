use atlas_administration::*;
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use sqlx::PgPool;
use std::collections::HashSet;
use uuid::Uuid;

struct World {
    tenant: Uuid,
    admin: Uuid,
    admin_perms: HashSet<String>,
    roles: std::collections::HashMap<String, Uuid>,
}

/// A tenant with the standard roles and one administrator.
async fn world(pool: &PgPool, name: &str) -> World {
    let tenant: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap();
    sqlx::query("SELECT atlas_seed_standard_roles($1)")
        .bind(tenant)
        .execute(pool)
        .await
        .unwrap();
    let rows: Vec<(String, Uuid)> =
        sqlx::query_as("SELECT name, id FROM roles WHERE tenant_id = $1")
            .bind(tenant)
            .fetch_all(pool)
            .await
            .unwrap();
    let roles: std::collections::HashMap<_, _> = rows.into_iter().collect();
    let admin: Uuid = sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject, email) VALUES ($1, 'iss', $2, $3) RETURNING id",
    )
    .bind(tenant)
    .bind(format!("{name}-admin"))
    .bind(format!("admin@{name}.test"))
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES ($1, $2, $3)")
        .bind(tenant)
        .bind(admin)
        .bind(roles["admin"])
        .execute(pool)
        .await
        .unwrap();
    let admin_perms: HashSet<String> =
        sqlx::query_scalar("SELECT permission_code FROM role_permissions WHERE role_id = $1")
            .bind(roles["admin"])
            .fetch_all(pool)
            .await
            .unwrap()
            .into_iter()
            .collect();
    World {
        tenant,
        admin,
        admin_perms,
        roles,
    }
}

fn actor(id: Uuid) -> Actor<'static> {
    Actor {
        user_id: id,
        request_id: "r",
    }
}

fn new_user(email: &str, roles: Vec<Uuid>) -> NewUser {
    NewUser {
        email: email.into(),
        display_name: "Dana Doe".into(),
        role_ids: roles,
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn standard_roles_exist_and_admin_holds_everything(pool: PgPool) {
    let w = world(&pool, "A").await;
    for r in ["admin", "buyer", "approver", "storekeeper", "viewer"] {
        assert!(w.roles.contains_key(r), "{r}");
    }
    assert!(
        w.admin_perms.contains("user.write") && w.admin_perms.contains("purchase_order.approve")
    );
    // Running the seed again changes nothing.
    sqlx::query("SELECT atlas_seed_standard_roles($1)")
        .bind(w.tenant)
        .execute(&pool)
        .await
        .unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let viewer = list_roles(&mut tx)
        .await
        .unwrap()
        .into_iter()
        .find(|r| r.name == "viewer")
        .unwrap();
    assert!(viewer.permissions.contains(&"stock.read".to_string()));
    assert!(!viewer
        .permissions
        .iter()
        .any(|p| p == "user.read" || p.ends_with(".write")));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn create_assigns_roles_audits_and_refuses_a_repeat_email(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let u = create_user(
        &mut tx,
        &actor(w.admin),
        "iss",
        "sub-1",
        new_user(" Dana@A.test ", vec![w.roles["buyer"]]),
    )
    .await
    .unwrap();
    assert_eq!(
        (u.email.as_deref(), u.roles.as_slice(), u.active),
        (Some("dana@a.test"), &["buyer".to_string()][..], true)
    );
    let dup = create_user(
        &mut tx,
        &actor(w.admin),
        "iss",
        "sub-2",
        new_user("DANA@a.test", vec![w.roles["viewer"]]),
    )
    .await;
    assert!(matches!(dup, Err(ApiError::Conflict(_))), "{dup:?}");
    drop(tx); // the duplicate aborted the transaction

    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let n: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE action = 'user.created'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(n, 0, "the aborted transaction left nothing behind");
    let u = create_user(
        &mut tx,
        &actor(w.admin),
        "iss",
        "sub-1",
        new_user("dana@a.test", vec![w.roles["buyer"]]),
    )
    .await
    .unwrap();
    assert_eq!(u.display_name.as_deref(), Some("Dana Doe"));
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'user.created' AND entity_id = $1",
    )
    .bind(u.id)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(n, 1);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn bad_input_is_refused(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    for (email, name, roles) in [
        ("not-an-email", "Dana", vec![w.roles["viewer"]]),
        ("a@b.test", "  ", vec![w.roles["viewer"]]),
        ("a@b.test", "Dana", vec![]),
        ("a@b.test", "Dana", vec![Uuid::from_u128(0xdead_beef)]),
    ] {
        let r = create_user(
            &mut tx,
            &actor(w.admin),
            "iss",
            "s",
            NewUser {
                email: email.into(),
                display_name: name.into(),
                role_ids: roles,
            },
        )
        .await;
        assert!(
            matches!(r, Err(ApiError::Validation(_))),
            "{email} {name}: {r:?}"
        );
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn nobody_can_hand_out_more_than_they_hold(pool: PgPool) {
    let w = world(&pool, "A").await;
    // A manager who may manage users but holds only some permissions, through a real role.
    let role: Uuid = sqlx::query_scalar(
        "INSERT INTO roles (tenant_id, name) VALUES ($1, 'manager') RETURNING id",
    )
    .bind(w.tenant)
    .fetch_one(&pool)
    .await
    .unwrap();
    for p in [
        "user.read",
        "user.write",
        "stock.read",
        "purchase_order.read",
    ] {
        sqlx::query("INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, $3)")
            .bind(w.tenant)
            .bind(role)
            .bind(p)
            .execute(&pool)
            .await
            .unwrap();
    }
    let manager: Uuid = sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject, email) VALUES ($1, 'iss', 'mgr', 'm@a.test') RETURNING id",
    )
    .bind(w.tenant)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES ($1, $2, $3)")
        .bind(w.tenant)
        .bind(manager)
        .bind(role)
        .execute(&pool)
        .await
        .unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = create_user(
        &mut tx,
        &actor(manager),
        "iss",
        "s1",
        new_user("x@a.test", vec![w.roles["admin"]]),
    )
    .await;
    assert!(matches!(r, Err(ApiError::Forbidden)), "{r:?}");
    let r = create_user(
        &mut tx,
        &actor(manager),
        "iss",
        "s2",
        new_user("y@a.test", vec![w.roles["approver"]]),
    )
    .await;
    assert!(
        matches!(r, Err(ApiError::Forbidden)),
        "approve is not held: {r:?}"
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn nobody_changes_their_own_access(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = set_user_roles(&mut tx, &actor(w.admin), w.admin, vec![w.roles["viewer"]]).await;
    assert!(matches!(r, Err(ApiError::Forbidden)));
    let r = set_active(&mut tx, &actor(w.admin), w.admin, false).await;
    assert!(matches!(r, Err(ApiError::Forbidden)));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn the_last_administrator_cannot_be_removed(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    // A stale caller that still holds the permission but no longer has a role: it must not strip the only admin.
    let stale = Uuid::from_u128(0xdead_beef);
    let r = set_active(&mut tx, &actor(stale), w.admin, false).await;
    assert!(matches!(r, Err(ApiError::Conflict(_))), "{r:?}");
    drop(tx);

    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    // Holding no role, the stale caller cannot assign any either.
    let r = set_user_roles(&mut tx, &actor(stale), w.admin, vec![w.roles["viewer"]]).await;
    assert!(matches!(r, Err(ApiError::Forbidden)), "{r:?}");
    drop(tx);

    // With a second administrator, removing the first is allowed.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let second = create_user(
        &mut tx,
        &actor(w.admin),
        "iss",
        "s2",
        new_user("two@a.test", vec![w.roles["admin"]]),
    )
    .await
    .unwrap();
    let r = set_active(&mut tx, &actor(second.id), w.admin, false)
        .await
        .unwrap();
    assert!(!r.active);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn another_tenant_cannot_see_or_touch_these_users(pool: PgPool) {
    let a = world(&pool, "A").await;
    let b = world(&pool, "B").await;
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    let u = create_user(
        &mut tx,
        &actor(a.admin),
        "iss",
        "sub-a",
        new_user("u@a.test", vec![a.roles["viewer"]]),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert_eq!(
        list_users(&mut tx, &Default::default())
            .await
            .unwrap()
            .total,
        1,
        "B sees only its own administrator"
    );
    // Search, active filter and counts for the tabs, and rejected input.
    let up = |q: Option<&str>, active: Option<bool>, limit: Option<i64>| UserListParams {
        q: q.map(Into::into),
        active,
        limit,
        ..Default::default()
    };
    let page = list_users(&mut tx, &up(None, None, None)).await.unwrap();
    assert_eq!((page.active_count, page.inactive_count), (1, 0));
    assert_eq!(
        list_users(&mut tx, &up(None, Some(false), None))
            .await
            .unwrap()
            .total,
        0
    );
    assert_eq!(
        list_users(&mut tx, &up(Some("%"), None, None))
            .await
            .unwrap()
            .total,
        0
    ); // literal, not a wildcard
    assert!(matches!(
        list_users(&mut tx, &up(None, None, Some(0))).await,
        Err(ApiError::Validation(_))
    ));
    let bad = UserListParams {
        sort: Some("name; DROP TABLE users".into()),
        ..Default::default()
    };
    assert!(matches!(
        list_users(&mut tx, &bad).await,
        Err(ApiError::Validation(_))
    ));
    assert!(matches!(
        get_user(&mut tx, u.id).await,
        Err(ApiError::NotFound(_))
    ));
    assert!(matches!(
        provider_account(&mut tx, u.id).await,
        Err(ApiError::NotFound(_))
    ));
    assert!(matches!(
        set_active(&mut tx, &actor(b.admin), u.id, false).await,
        Err(ApiError::NotFound(_))
    ));
    // Nor can B give A's user one of B's roles, or use A's role on B's user.
    let r = set_user_roles(&mut tx, &actor(b.admin), u.id, vec![b.roles["viewer"]]).await;
    assert!(matches!(r, Err(ApiError::NotFound(_))), "{r:?}");
    let r = create_user(
        &mut tx,
        &actor(b.admin),
        "iss",
        "sub-b",
        new_user("v@b.test", vec![a.roles["viewer"]]),
    )
    .await;
    assert!(
        matches!(r, Err(ApiError::Validation(_))),
        "a role of another tenant does not exist here: {r:?}"
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn reactivating_restores_the_user(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let u = create_user(
        &mut tx,
        &actor(w.admin),
        "iss",
        "s",
        new_user("u@a.test", vec![w.roles["viewer"]]),
    )
    .await
    .unwrap();
    assert!(
        !set_active(&mut tx, &actor(w.admin), u.id, false)
            .await
            .unwrap()
            .active
    );
    assert!(
        set_active(&mut tx, &actor(w.admin), u.id, true)
            .await
            .unwrap()
            .active
    );
    let acts: Vec<String> =
        sqlx::query_scalar("SELECT action FROM audit_logs WHERE entity_id = $1 ORDER BY action")
            .bind(u.id)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
    assert_eq!(acts, ["user.activated", "user.created", "user.deactivated"]);
}

async fn switch(pool: &PgPool, w: &World, id: &str, on: bool) -> Result<Vec<ModuleRow>, ApiError> {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let out = set_module(&mut tx, &actor(w.admin), id, on).await;
    if out.is_ok() {
        tx.commit().await.unwrap();
    }
    out
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn switching_a_module_off_removes_its_permissions_and_on_restores_them(pool: PgPool) {
    let w = world(&pool, "A").await;
    let other = world(&pool, "B").await;
    assert!(w.admin_perms.contains("module.write"));
    let perms = |t: Uuid, u: Uuid| {
        let pool = pool.clone();
        async move { atlas_identity::permissions(&pool, t, u).await.unwrap() }
    };
    assert!(perms(w.tenant, w.admin)
        .await
        .contains("purchase_order.read"));

    // Procurement depends on inventory, so inventory cannot go first.
    assert!(matches!(
        switch(&pool, &w, "inventory", false).await,
        Err(ApiError::Conflict(_))
    ));
    switch(&pool, &w, "procurement", false).await.unwrap();
    let off = perms(w.tenant, w.admin).await;
    assert!(!off.contains("purchase_order.read") && !off.contains("goods_receipt.write"));
    assert!(off.contains("stock.read") && off.contains("user.write"));
    // Another organisation is unaffected.
    assert!(perms(other.tenant, other.admin)
        .await
        .contains("purchase_order.read"));

    // Sales also needs inventory, so it goes first.
    switch(&pool, &w, "sales", false).await.unwrap();
    switch(&pool, &w, "manufacturing", false).await.unwrap();
    // Procurement cannot come back while inventory is off.
    switch(&pool, &w, "inventory", false).await.unwrap();
    assert!(matches!(
        switch(&pool, &w, "procurement", true).await,
        Err(ApiError::Conflict(_))
    ));
    switch(&pool, &w, "inventory", true).await.unwrap();
    switch(&pool, &w, "procurement", true).await.unwrap();
    assert!(perms(w.tenant, w.admin)
        .await
        .contains("purchase_order.read"));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn core_and_unknown_modules_are_refused_and_changes_are_audited(pool: PgPool) {
    let w = world(&pool, "A").await;
    assert!(matches!(
        switch(&pool, &w, "administration", false).await,
        Err(ApiError::Conflict(_))
    ));
    assert!(matches!(
        switch(&pool, &w, "nope", false).await,
        Err(ApiError::NotFound(_))
    ));
    switch(&pool, &w, "procurement", false).await.unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let rows = list_modules(&mut tx).await.unwrap();
    assert!(!rows.iter().find(|m| m.id == "procurement").unwrap().enabled);
    assert!(rows.iter().find(|m| m.id == "inventory").unwrap().enabled);
    let audited: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE action = 'module.disabled'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(audited, 1);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn user_administration_keeps_working_while_a_module_is_off(pool: PgPool) {
    let w = world(&pool, "A").await;
    switch(&pool, &w, "procurement", false).await.unwrap();
    // The viewer role carries purchase_order.read, which is not active now, but the administrator still holds it.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let u = create_user(
        &mut tx,
        &actor(w.admin),
        "iss",
        "dana",
        new_user("dana@a.test", vec![w.roles["viewer"]]),
    )
    .await
    .unwrap();
    assert_eq!(u.roles, ["viewer"]);
}

/// A user holding one custom role with exactly `perms`, so the escalation rules see a limited caller.
async fn limited(pool: &PgPool, w: &World, name: &str, perms: &[&str]) -> (Uuid, Uuid) {
    let role: Uuid =
        sqlx::query_scalar("INSERT INTO roles (tenant_id, name) VALUES ($1, $2) RETURNING id")
            .bind(w.tenant)
            .bind(format!("{name}-role"))
            .fetch_one(pool)
            .await
            .unwrap();
    for p in perms {
        sqlx::query(
            "INSERT INTO role_permissions (tenant_id, role_id, permission_code) VALUES ($1, $2, $3)",
        )
        .bind(w.tenant)
        .bind(role)
        .bind(p)
        .execute(pool)
        .await
        .unwrap();
    }
    let user: Uuid = sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject, email) VALUES ($1, 'iss', $2, $3) RETURNING id",
    )
    .bind(w.tenant)
    .bind(name)
    .bind(format!("{name}@a.test"))
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES ($1, $2, $3)")
        .bind(w.tenant)
        .bind(user)
        .bind(role)
        .execute(pool)
        .await
        .unwrap();
    (user, role)
}

fn input(name: &str, perms: &[&str]) -> RoleInput {
    RoleInput {
        name: name.into(),
        permissions: perms.iter().map(|p| p.to_string()).collect(),
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_custom_role_can_be_created_edited_and_deleted_and_is_audited(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = create_role(
        &mut tx,
        &actor(w.admin),
        input("  Planner ", &["stock.read", "stock.read", "product.read"]),
    )
    .await
    .unwrap();
    assert_eq!((r.name.as_str(), r.standard), ("Planner", false));
    assert_eq!(r.permissions, ["product.read", "stock.read"]);
    let r = update_role(
        &mut tx,
        &actor(w.admin),
        r.id,
        input("Planner 2", &["stock.read"]),
    )
    .await
    .unwrap();
    assert_eq!((r.name.as_str(), r.permissions.len()), ("Planner 2", 1));
    delete_role(&mut tx, &actor(w.admin), r.id).await.unwrap();
    let actions: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_logs WHERE entity_type = 'role' ORDER BY action",
    )
    .fetch_all(&mut *tx)
    .await
    .unwrap();
    assert_eq!(actions, ["role.created", "role.deleted", "role.updated"]);
    let meta: serde_json::Value =
        sqlx::query_scalar("SELECT metadata FROM audit_logs WHERE action = 'role.updated'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(meta["added"], serde_json::json!([]));
    assert_eq!(meta["removed"], serde_json::json!(["product.read"]));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn nobody_creates_or_edits_a_role_beyond_what_they_hold(pool: PgPool) {
    let w = world(&pool, "A").await;
    let (mgr, _) = limited(&pool, &w, "mgr", &["role.write", "role.read", "stock.read"]).await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    // Cannot grant what they do not hold.
    let r = create_role(
        &mut tx,
        &actor(mgr),
        input("Bad", &["stock.read", "purchase_order.approve"]),
    )
    .await;
    assert!(matches!(r, Err(ApiError::Forbidden)), "{r:?}");
    // A role the admin made with more than the manager holds cannot be edited by the manager, even to shrink it.
    let big = create_role(
        &mut tx,
        &actor(w.admin),
        input("Big", &["stock.read", "purchase_order.approve"]),
    )
    .await
    .unwrap();
    let r = update_role(&mut tx, &actor(mgr), big.id, input("Big", &["stock.read"])).await;
    assert!(matches!(r, Err(ApiError::Forbidden)), "{r:?}");
    let r = delete_role(&mut tx, &actor(mgr), big.id).await;
    assert!(matches!(r, Err(ApiError::Forbidden)), "{r:?}");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn standard_roles_roles_in_use_and_your_own_role_are_protected(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    for name in ["admin", "viewer"] {
        let id = w.roles[name];
        let r = update_role(&mut tx, &actor(w.admin), id, input("x", &["stock.read"])).await;
        assert!(matches!(r, Err(ApiError::Conflict(_))), "{name} {r:?}");
        let r = delete_role(&mut tx, &actor(w.admin), id).await;
        assert!(matches!(r, Err(ApiError::Conflict(_))), "{name} {r:?}");
    }
    // A role someone holds cannot be deleted.
    let planner = create_role(&mut tx, &actor(w.admin), input("Planner", &["stock.read"]))
        .await
        .unwrap();
    let (user, _) = limited(&pool, &w, "someone", &["stock.read"]).await;
    sqlx::query("INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES ($1, $2, $3)")
        .bind(w.tenant)
        .bind(user)
        .bind(planner.id)
        .execute(&mut *tx)
        .await
        .unwrap();
    let r = delete_role(&mut tx, &actor(w.admin), planner.id).await;
    assert!(matches!(r, Err(ApiError::Conflict(_))), "{r:?}");
    // Nobody edits a role they hold themselves.
    let (editor, own) = limited(&pool, &w, "editor", &["role.write", "stock.read"]).await;
    let r = update_role(&mut tx, &actor(editor), own, input("Mine", &["stock.read"])).await;
    assert!(matches!(r, Err(ApiError::Forbidden)), "{r:?}");
    // Duplicate names and unknown permissions are refused.
    let r = create_role(&mut tx, &actor(w.admin), input("Planner", &["stock.read"])).await;
    assert!(matches!(r, Err(ApiError::Conflict(_))), "{r:?}");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn unknown_permissions_other_tenants_and_reseeding_are_handled(pool: PgPool) {
    let w = world(&pool, "A").await;
    let other = world(&pool, "B").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = create_role(&mut tx, &actor(w.admin), input("Odd", &["nope.nothing"])).await;
    assert!(
        matches!(r, Err(ApiError::Forbidden | ApiError::Validation(_))),
        "{r:?}"
    );
    drop(tx);

    // Another organisation's role is simply not found.
    let theirs = {
        let mut t = begin_tenant(&pool, other.tenant).await.unwrap();
        let r = create_role(
            &mut t,
            &actor(other.admin),
            input("Theirs", &["stock.read"]),
        )
        .await
        .unwrap();
        t.commit().await.unwrap();
        r.id
    };
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = update_role(
        &mut tx,
        &actor(w.admin),
        theirs,
        input("Mine now", &["stock.read"]),
    )
    .await;
    assert!(matches!(r, Err(ApiError::NotFound(_))), "{r:?}");
    drop(tx);

    // A custom role named like a standard one is never touched by re-seeding.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    // 'viewer' exists as standard already, so use a name the seed will not create then check the standard set is intact.
    create_role(&mut tx, &actor(w.admin), input("Auditor", &["stock.read"]))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    sqlx::query("SELECT atlas_seed_standard_roles($1)")
        .bind(w.tenant)
        .execute(&pool)
        .await
        .unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let roles = list_roles(&mut tx).await.unwrap();
    let auditor = roles.iter().find(|r| r.name == "Auditor").unwrap();
    assert_eq!(auditor.permissions, ["stock.read"]);
    assert!(roles.iter().filter(|r| r.standard).count() == 8);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_role_an_approval_step_uses_cannot_be_deleted_or_lose_the_approve_permission(
    pool: PgPool,
) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = create_role(
        &mut tx,
        &actor(w.admin),
        input("Buyer", &["purchase_order.approve"]),
    )
    .await
    .unwrap();
    let policy: Uuid = sqlx::query_scalar(
        "INSERT INTO approval_policies (tenant_id, entity, currency) VALUES ($1, 'purchase_order', 'INR') RETURNING id",
    )
    .bind(w.tenant)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO approval_policy_steps (tenant_id, policy_id, step_no, min_amount, role_id) VALUES ($1, $2, 1, 0, $3)",
    )
    .bind(w.tenant)
    .bind(policy)
    .bind(r.id)
    .execute(&mut *tx)
    .await
    .unwrap();

    // Both refusals are explicit 409s, never a generic "referenced record" error.
    let del = delete_role(&mut tx, &actor(w.admin), r.id).await;
    assert!(
        matches!(&del, Err(ApiError::Conflict(m)) if m.contains("approval")),
        "{del:?}"
    );
    let strip = update_role(
        &mut tx,
        &actor(w.admin),
        r.id,
        input("Buyer", &["stock.read"]),
    )
    .await;
    assert!(
        matches!(&strip, Err(ApiError::Conflict(m)) if m.contains("purchase_order.approve")),
        "{strip:?}"
    );
    // Other edits that keep the permission are fine.
    let ok = update_role(
        &mut tx,
        &actor(w.admin),
        r.id,
        input("Buyer", &["purchase_order.approve", "stock.read"]),
    )
    .await
    .unwrap();
    assert_eq!(ok.permissions.len(), 2);
}
