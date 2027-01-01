//! Partner network (ADR 0026): invitation lifecycle, the cross-tenant exchange and what the database refuses.
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_partners::incoming::{
    self, ConfirmLineInput, IncomingConfirmInput, IncomingInvoiceInput, IncomingRejectInput,
    IncomingShipInput,
};
use atlas_partners::messages::{self, process_inbox};
use atlas_partners::{accept, decline, invite, list_links, preview, revoke, PartnerInviteInput};
use atlas_procurement::{NewLine, PurchaseOrderInput};
use rust_decimal::Decimal;
use sqlx::PgPool;
use std::str::FromStr;
use uuid::Uuid;

struct W {
    tenant: Uuid,
    user: Uuid,
    approver: Uuid,
    supplier: Uuid,
    customer: Uuid,
    warehouse: Uuid,
    p1: Uuid,
}

fn d(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}

fn act(id: Uuid) -> Actor<'static> {
    Actor {
        user_id: id,
        request_id: "t",
    }
}

/// An organisation with two users, a company, warehouse, unit, product, one supplier and one customer record (committed).
async fn world(pool: &PgPool, name: &str) -> W {
    let tenant: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap();
    let mut users = Vec::new();
    for s in ["user", "approver"] {
        users.push(
            sqlx::query_scalar::<_, Uuid>("INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', $2) RETURNING id")
                .bind(tenant)
                .bind(format!("{name}-{s}"))
                .fetch_one(pool)
                .await
                .unwrap(),
        );
    }
    let a = act(users[0]);
    let mut tx = begin_tenant(pool, tenant).await.unwrap();
    let co = atlas_organisation::create_company(
        &mut tx,
        &a,
        atlas_organisation::NewCompany { name: "Co".into() },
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
    let cus = atlas_master_data::customers::create(
        &mut tx,
        &a,
        atlas_master_data::customers::NewCustomer {
            code: "C1".into(),
            name: "Customer".into(),
            email: None,
            phone: None,
            payment_terms_days: None,
            credit_limit: None,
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
            name: "Widget".into(),
            unit_id: unit.id,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    W {
        tenant,
        user: users[0],
        approver: users[1],
        supplier: sup.id,
        customer: cus.id,
        warehouse: wh.id,
        p1: p1.id,
    }
}

fn token_of(path: &str) -> String {
    path.split("token=").nth(1).unwrap().to_string()
}

/// Buyer `a` invites its supplier; `b` accepts, creating a customer record. Returns (buyer link key, link ids).
async fn connect(pool: &PgPool, a: &W, b: &W) -> Uuid {
    let mut tx = begin_tenant(pool, a.tenant).await.unwrap();
    let inv = invite(
        &mut tx,
        &act(a.user),
        PartnerInviteInput {
            kind: "supplier".into(),
            party_id: a.supplier,
            email: "sales@supplier.test".into(),
        },
        "http://atlas.test",
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin_tenant(pool, b.tenant).await.unwrap();
    accept(&mut tx, &act(b.user), &token_of(&inv.path), None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    inv.link.link_key
}

async fn approved_po(pool: &PgPool, w: &W) -> Uuid {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let po = atlas_procurement::create(
        &mut tx,
        &act(w.user),
        PurchaseOrderInput {
            order_date: None,
            exchange_rate: None,
            supplier_id: w.supplier,
            warehouse_id: w.warehouse,
            currency: None,
            expected_date: None,
            notes: None,
            extensions: None,
            lines: vec![NewLine {
                product_id: w.p1,
                quantity: d("10"),
                unit_price: d("2.50"),
                tax_rate: None,
                tax_code_id: None,
                tax_group_id: None,
                unit_id: None,
                extensions: None,
            }],
        },
    )
    .await
    .unwrap();
    atlas_procurement::approve(&mut tx, &act(w.approver), po.header.id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    po.header.id
}

async fn count(pool: &PgPool, tenant: Uuid, table: &str) -> i64 {
    let mut tx = begin_tenant(pool, tenant).await.unwrap();
    let n = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    n
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn invitation_lifecycle(pool: PgPool) {
    let (a, b) = (world(&pool, "buyer").await, world(&pool, "supplier").await);
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    let inv = invite(
        &mut tx,
        &act(a.user),
        PartnerInviteInput {
            kind: "supplier".into(),
            party_id: a.supplier,
            email: " Sales@Supplier.test ".into(),
        },
        "http://atlas.test/",
    )
    .await
    .unwrap();
    assert_eq!(inv.link.status, "invited");
    assert_eq!(
        inv.link.counterparty_email.as_deref(),
        Some("sales@supplier.test")
    );
    // The email carries the link; only a hash is stored.
    let (body,): (String,) = sqlx::query_as("SELECT body FROM mail_outbox")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let token = token_of(&inv.path);
    assert!(body.contains(&format!("http://atlas.test{}", inv.path)));
    let stored: Option<String> = sqlx::query_scalar("SELECT token_hash FROM partner_links")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_ne!(stored.as_deref(), Some(token.as_str()));
    // Bad input.
    assert!(matches!(
        invite(
            &mut tx,
            &act(a.user),
            PartnerInviteInput {
                kind: "supplier".into(),
                party_id: Uuid::new_v4(),
                email: "x@y.test".into()
            },
            "u"
        )
        .await,
        Err(ApiError::NotFound(_))
    ));
    tx.commit().await.unwrap();

    // Anyone with the token sees who invites; a wrong token sees nothing, and so does an empty one.
    let mut c = pool.acquire().await.unwrap();
    let p = preview(&mut c, &token).await.unwrap().unwrap();
    assert_eq!(
        (p.inviter_name.as_str(), p.inviter_is.as_str()),
        ("buyer", "buyer")
    );
    assert!(preview(&mut c, "nope").await.unwrap().is_none());
    drop(c);

    // The wrong token cannot accept; the inviter's own organisation cannot accept; nothing was created by the failures.
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert!(matches!(
        accept(&mut tx, &act(b.user), "wrong", None).await,
        Err(ApiError::NotFound(_))
    ));
    drop(tx);
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    assert!(matches!(
        accept(&mut tx, &act(a.user), &token, Some(a.customer)).await,
        Err(ApiError::Validation(_))
    ));
    drop(tx);
    assert_eq!(count(&pool, b.tenant, "customers").await, 1);

    // B accepts and a customer record named after the buyer appears.
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    let mine = accept(&mut tx, &act(b.user), &token, None).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        (
            mine.status.as_str(),
            mine.local_kind.as_str(),
            mine.direction.as_str()
        ),
        ("active", "customer", "incoming")
    );
    assert_eq!(mine.party_name, "buyer");
    assert_eq!(mine.counterparty_name.as_deref(), Some("buyer"));
    assert_eq!(count(&pool, b.tenant, "customers").await, 2);
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    let theirs = list_links(&mut tx).await.unwrap();
    assert_eq!(theirs[0].status, "active");
    assert_eq!(theirs[0].counterparty_name.as_deref(), Some("supplier"));
    drop(tx);

    // Single use: the same token is now just "not found", for preview, accept and decline alike.
    let mut c = pool.acquire().await.unwrap();
    assert!(preview(&mut c, &token).await.unwrap().is_none());
    assert!(!decline(&mut c, &token).await.unwrap());
    drop(c);
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert!(matches!(
        accept(&mut tx, &act(b.user), &token, None).await,
        Err(ApiError::NotFound(_))
    ));
    drop(tx);
    // An organisation that is connected cannot be invited again.
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    assert!(matches!(
        invite(
            &mut tx,
            &act(a.user),
            PartnerInviteInput {
                kind: "supplier".into(),
                party_id: a.supplier,
                email: "x@y.test".into()
            },
            "u"
        )
        .await,
        Err(ApiError::Conflict(_))
    ));
    drop(tx);

    // Revoke from the supplier's side closes both rows, audits and notifies both sides.
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert_eq!(
        revoke(&mut tx, &act(b.user), mine.id).await.unwrap().status,
        "revoked"
    );
    tx.commit().await.unwrap();
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    assert_eq!(list_links(&mut tx).await.unwrap()[0].status, "revoked");
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'partner.link_revoked_by_counterparty'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(n, 1);
    drop(tx);
    // Revoking twice finds nothing.
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert!(matches!(
        revoke(&mut tx, &act(b.user), mine.id).await,
        Err(ApiError::NotFound(_))
    ));
    drop(tx);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn an_expired_invitation_cannot_be_used_and_inviting_again_renews_it(pool: PgPool) {
    let (a, b) = (world(&pool, "buyer").await, world(&pool, "supplier").await);
    let send = |email: &'static str| {
        let pool = pool.clone();
        let (user, supplier, tenant) = (a.user, a.supplier, a.tenant);
        async move {
            let mut tx = begin_tenant(&pool, tenant).await.unwrap();
            let inv = invite(
                &mut tx,
                &act(user),
                PartnerInviteInput {
                    kind: "supplier".into(),
                    party_id: supplier,
                    email: email.into(),
                },
                "u",
            )
            .await
            .unwrap();
            tx.commit().await.unwrap();
            inv
        }
    };
    let first = send("one@x.test").await;
    sqlx::query("UPDATE partner_links SET expires_at = now() - interval '1 minute'")
        .execute(&pool)
        .await
        .unwrap();
    let mut c = pool.acquire().await.unwrap();
    assert!(preview(&mut c, &token_of(&first.path))
        .await
        .unwrap()
        .is_none());
    drop(c);
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    // Expired looks like any other dead token to the caller; the function itself still says PA002 if it is ever reached.
    assert!(matches!(
        accept(&mut tx, &act(b.user), &token_of(&first.path), None).await,
        Err(ApiError::NotFound(_))
    ));
    let r = sqlx::query(
        "SELECT * FROM partner_accept(encode(sha256(convert_to($1, 'UTF8')), 'hex'), $2, $3)",
    )
    .bind(token_of(&first.path))
    .bind(b.customer)
    .bind(b.user)
    .execute(&mut *tx)
    .await;
    assert_eq!(
        r.unwrap_err()
            .as_database_error()
            .unwrap()
            .code()
            .as_deref(),
        Some("PA002")
    );
    drop(tx);
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    assert_eq!(list_links(&mut tx).await.unwrap()[0].status, "expired");
    drop(tx);
    // Inviting again keeps the one link, replaces the token, and the old token is dead.
    let second = send("two@x.test").await;
    assert_eq!(first.link.id, second.link.id);
    assert_ne!(first.path, second.path);
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert!(matches!(
        accept(&mut tx, &act(b.user), &token_of(&first.path), None).await,
        Err(ApiError::NotFound(_))
    ));
    drop(tx);
    // Declining closes it for good.
    let mut c = pool.acquire().await.unwrap();
    assert!(decline(&mut c, &token_of(&second.path)).await.unwrap());
    drop(c);
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    assert_eq!(list_links(&mut tx).await.unwrap()[0].status, "declined");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_third_organisation_sees_nothing_and_cannot_touch_a_link(pool: PgPool) {
    let (a, b, c) = (
        world(&pool, "buyer").await,
        world(&pool, "supplier").await,
        world(&pool, "stranger").await,
    );
    let key = connect(&pool, &a, &b).await;
    let po = approved_po(&pool, &a).await;
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    messages::send_purchase_order(&mut tx, &act(a.user), po)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    process_inbox(&pool, b.tenant).await.unwrap();

    // Both ends see the message; nobody else sees anything of the exchange.
    assert_eq!(count(&pool, a.tenant, "partner_messages").await, 1);
    assert_eq!(count(&pool, b.tenant, "partner_messages").await, 1);
    for t in [
        "partner_messages",
        "partner_links",
        "partner_inbox",
        "incoming_orders",
        "incoming_order_lines",
        "purchase_order_partner_events",
    ] {
        assert_eq!(
            count(&pool, c.tenant, t).await,
            0,
            "{t} leaked to a third organisation"
        );
    }
    // Neither participant reads the other's tables.
    assert_eq!(count(&pool, a.tenant, "incoming_orders").await, 0);
    assert_eq!(
        count(&pool, b.tenant, "purchase_order_partner_events").await,
        0
    );
    assert_eq!(count(&pool, b.tenant, "partner_inbox").await, 1);
    assert_eq!(count(&pool, a.tenant, "partner_inbox").await, 0);

    // C cannot reuse the link key (unique per direction) nor revoke the link (it finds none of its own).
    let mut tx = begin_tenant(&pool, c.tenant).await.unwrap();
    let r = sqlx::query(
        "INSERT INTO partner_links (tenant_id, link_key, direction, local_kind, supplier_id, status, token_hash, expires_at)
         VALUES (current_setting('app.tenant_id')::uuid, $1, 'outgoing', 'supplier', $2, 'invited', repeat('a', 64), now() + interval '1 day')",
    )
    .bind(key)
    .bind(c.supplier)
    .execute(&mut *tx)
    .await;
    assert!(r.is_err());
    drop(tx);
    let mut tx = begin_tenant(&pool, c.tenant).await.unwrap();
    assert!(sqlx::query("SELECT partner_revoke($1)")
        .bind(key)
        .execute(&mut *tx)
        .await
        .is_err());
    drop(tx);
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    assert_eq!(list_links(&mut tx).await.unwrap()[0].status, "active");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn the_database_refuses_forged_messages_and_forged_links(pool: PgPool) {
    let (a, b, c) = (
        world(&pool, "buyer").await,
        world(&pool, "supplier").await,
        world(&pool, "stranger").await,
    );
    let key = connect(&pool, &a, &b).await;
    let insert = "INSERT INTO partner_messages (link_key, sender_tenant_id, recipient_tenant_id, kind, payload, sender_doc_id, dedupe_key)
                  VALUES ($1, $2, $3, $4, '{}', gen_random_uuid(), gen_random_uuid()::text)";
    let try_insert = |tenant: Uuid, sender: Uuid, recipient: Uuid, kind: &'static str| {
        let pool = pool.clone();
        async move {
            let mut tx = begin_tenant(&pool, tenant).await.unwrap();
            sqlx::query(insert)
                .bind(key)
                .bind(sender)
                .bind(recipient)
                .bind(kind)
                .execute(&mut *tx)
                .await
                .is_ok()
        }
    };
    // The legitimate ones are accepted by the policy: buyer sends a purchase order, supplier an invoice.
    assert!(try_insert(a.tenant, a.tenant, b.tenant, "purchase_order").await);
    assert!(try_insert(b.tenant, b.tenant, a.tenant, "invoice").await);
    // Forged sender: C claims to be A, A claims to be B.
    assert!(!try_insert(c.tenant, a.tenant, b.tenant, "purchase_order").await);
    assert!(!try_insert(a.tenant, b.tenant, a.tenant, "invoice").await);
    // Wrong recipient: A addresses its own link's message to C.
    assert!(!try_insert(a.tenant, a.tenant, c.tenant, "purchase_order").await);
    // Stranger on the real link key.
    assert!(!try_insert(c.tenant, c.tenant, a.tenant, "purchase_order").await);
    // Wrong side of the trade: a supplier cannot send a purchase order, a buyer cannot send an invoice.
    assert!(!try_insert(b.tenant, b.tenant, a.tenant, "purchase_order").await);
    assert!(!try_insert(a.tenant, a.tenant, b.tenant, "invoice").await);
    // Append-only: no update, no delete.
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    assert!(sqlx::query("UPDATE partner_messages SET kind = 'invoice'")
        .execute(&mut *tx)
        .await
        .is_err());
    drop(tx);
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    assert!(sqlx::query("DELETE FROM partner_messages")
        .execute(&mut *tx)
        .await
        .is_err());
    drop(tx);
    // A link cannot be made active, or pointed at another organisation, by the application role.
    let mut tx = begin_tenant(&pool, c.tenant).await.unwrap();
    let forged = sqlx::query(
        "INSERT INTO partner_links (tenant_id, link_key, direction, local_kind, supplier_id, counterparty_tenant_id, status)
         VALUES (current_setting('app.tenant_id')::uuid, gen_random_uuid(), 'incoming', 'supplier', $1, $2, 'active')",
    )
    .bind(c.supplier)
    .bind(a.tenant)
    .execute(&mut *tx)
    .await;
    assert!(forged.is_err());
    drop(tx);
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    assert!(
        sqlx::query("UPDATE partner_links SET status = 'active', counterparty_tenant_id = $1")
            .bind(c.tenant)
            .execute(&mut *tx)
            .await
            .is_err()
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn only_an_active_link_can_send_and_sending_twice_writes_once(pool: PgPool) {
    let (a, b) = (world(&pool, "buyer").await, world(&pool, "supplier").await);
    let po = approved_po(&pool, &a).await;
    // Not connected yet.
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    assert!(matches!(
        messages::send_purchase_order(&mut tx, &act(a.user), po).await,
        Err(ApiError::Conflict(_))
    ));
    drop(tx);
    connect(&pool, &a, &b).await;
    // A draft order cannot be sent.
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    let draft = atlas_procurement::create(
        &mut tx,
        &act(a.user),
        PurchaseOrderInput {
            order_date: None,
            exchange_rate: None,
            supplier_id: a.supplier,
            warehouse_id: a.warehouse,
            currency: None,
            expected_date: None,
            notes: None,
            extensions: None,
            lines: vec![NewLine {
                product_id: a.p1,
                quantity: d("1"),
                unit_price: d("1"),
                tax_rate: None,
                tax_code_id: None,
                tax_group_id: None,
                unit_id: None,
                extensions: None,
            }],
        },
    )
    .await
    .unwrap();
    assert!(matches!(
        messages::send_purchase_order(&mut tx, &act(a.user), draft.header.id).await,
        Err(ApiError::Conflict(_))
    ));
    tx.commit().await.unwrap();
    // Sending twice: one message, the second says so.
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    let first = messages::send_purchase_order(&mut tx, &act(a.user), po)
        .await
        .unwrap();
    let again = messages::send_purchase_order(&mut tx, &act(a.user), po)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(!first.already_sent && again.already_sent);
    assert_eq!(first.message_id, again.message_id);
    assert_eq!(count(&pool, a.tenant, "partner_messages").await, 1);
    assert_eq!(
        count(&pool, a.tenant, "purchase_order_partner_events").await,
        1
    );
    // After a revoke nothing more can be sent, by Rust or by raw SQL.
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    let link = list_links(&mut tx).await.unwrap().remove(0);
    revoke(&mut tx, &act(a.user), link.id).await.unwrap();
    let r = sqlx::query(
        "INSERT INTO partner_messages (link_key, sender_tenant_id, recipient_tenant_id, kind, payload, sender_doc_id, dedupe_key)
         VALUES ($1, $2, $3, 'purchase_order', '{}', gen_random_uuid(), 'x')",
    )
    .bind(link.link_key)
    .bind(a.tenant)
    .bind(b.tenant)
    .execute(&mut *tx)
    .await;
    assert!(r.is_err());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn the_whole_exchange_lands_as_drafts_and_notifications(pool: PgPool) {
    let (a, b) = (world(&pool, "buyer").await, world(&pool, "supplier").await);
    // The supplier's organisation has an administrator who should hear about the order.
    sqlx::query("SELECT atlas_seed_standard_roles($1)")
        .bind(b.tenant)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_roles (tenant_id, user_id, role_id) SELECT $1, $2, id FROM roles WHERE tenant_id = $1 AND name = 'sales_clerk'")
        .bind(b.tenant)
        .bind(b.user)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("SELECT atlas_seed_standard_roles($1)")
        .bind(a.tenant)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_roles (tenant_id, user_id, role_id) SELECT $1, $2, id FROM roles WHERE tenant_id = $1 AND name = 'buyer'")
        .bind(a.tenant)
        .bind(a.user)
        .execute(&pool)
        .await
        .unwrap();
    connect(&pool, &a, &b).await;
    let po = approved_po(&pool, &a).await;

    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    messages::send_purchase_order(&mut tx, &act(a.user), po)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(process_inbox(&pool, b.tenant).await.unwrap(), 1);
    // Replaying the processing does nothing.
    assert_eq!(process_inbox(&pool, b.tenant).await.unwrap(), 0);

    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    let list = incoming::list(&mut tx, None).await.unwrap();
    assert_eq!(list.len(), 1);
    let order = incoming::get(&mut tx, list[0].id).await.unwrap();
    assert_eq!(
        (
            order.summary.status.as_str(),
            order.summary.customer_name.as_str()
        ),
        ("received", "buyer")
    );
    assert_eq!(order.lines.len(), 1);
    assert_eq!(order.summary.total, d("25.00"));
    let notified: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE user_id = $1 AND kind = 'partner_event'",
    )
    .bind(b.user)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(notified, 1);
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE action = 'partner.message_received'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(audited, 1);
    // Nothing can be shipped or invoiced before it is confirmed; the answer must cover the lines and not exceed them.
    assert!(matches!(
        incoming::ship(
            &mut tx,
            &act(b.user),
            order.summary.id,
            IncomingShipInput {
                ship_date: "2026-03-01".parse().unwrap(),
                expected_arrival: None,
                reference: None,
                lines: vec![]
            }
        )
        .await,
        Err(ApiError::Conflict(_))
    ));
    assert!(matches!(
        incoming::confirm(
            &mut tx,
            &act(b.user),
            order.summary.id,
            IncomingConfirmInput {
                lines: vec![ConfirmLineInput {
                    line_no: 1,
                    quantity: d("11"),
                    date: None
                }]
            }
        )
        .await,
        Err(ApiError::Validation(_))
    ));
    assert!(matches!(
        incoming::confirm(
            &mut tx,
            &act(b.user),
            order.summary.id,
            IncomingConfirmInput { lines: vec![] }
        )
        .await,
        Err(ApiError::Validation(_))
    ));
    drop(tx);

    // Confirm 8 of 10 for a given date.
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    let sent = incoming::confirm(
        &mut tx,
        &act(b.user),
        order.summary.id,
        IncomingConfirmInput {
            lines: vec![ConfirmLineInput {
                line_no: 1,
                quantity: d("8"),
                date: Some("2026-03-10".parse().unwrap()),
            }],
        },
    )
    .await
    .unwrap();
    assert!(matches!(
        incoming::reject(
            &mut tx,
            &act(b.user),
            order.summary.id,
            IncomingRejectInput {
                reason: "too late".into()
            }
        )
        .await,
        Err(ApiError::Conflict(_))
    ));
    tx.commit().await.unwrap();
    assert_eq!(process_inbox(&pool, sent.recipient).await.unwrap(), 1);
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    let st = messages::po_partner(&mut tx, po).await.unwrap();
    assert_eq!(st.status.as_deref(), Some("confirmed"));
    assert_eq!(
        st.events
            .iter()
            .map(|e| e.kind.as_str())
            .collect::<Vec<_>>(),
        ["sent", "confirmed"]
    );
    assert_eq!(st.events[1].detail["lines"][0]["quantity"], "8");
    assert!(st.connected && st.sent);
    drop(tx);

    // Ship notice, then invoice: the buyer gets a status and a DRAFT supplier invoice (never posted).
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    incoming::ship(
        &mut tx,
        &act(b.user),
        order.summary.id,
        IncomingShipInput {
            ship_date: "2026-03-05".parse().unwrap(),
            expected_arrival: Some("2026-03-09".parse().unwrap()),
            reference: Some("TRK-1".into()),
            lines: vec![],
        },
    )
    .await
    .unwrap();
    assert!(matches!(
        incoming::ship(
            &mut tx,
            &act(b.user),
            order.summary.id,
            IncomingShipInput {
                ship_date: "2026-03-05".parse().unwrap(),
                expected_arrival: None,
                reference: None,
                lines: vec![]
            }
        )
        .await,
        Err(ApiError::Conflict(_))
    ));
    incoming::invoice(
        &mut tx,
        &act(b.user),
        order.summary.id,
        IncomingInvoiceInput {
            invoice_number: "INV-77".into(),
            invoice_date: "2026-03-06".parse().unwrap(),
            due_date: "2026-04-05".parse().unwrap(),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(process_inbox(&pool, a.tenant).await.unwrap(), 2);
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    let st = messages::po_partner(&mut tx, po).await.unwrap();
    assert_eq!(st.status.as_deref(), Some("invoiced"));
    assert!(st
        .events
        .iter()
        .any(|e| e.kind == "shipped"
            && d(e.detail["lines"][0]["quantity"].as_str().unwrap()) == d("8")));
    let (status, number, total): (String, String, Decimal) =
        sqlx::query_as("SELECT status, supplier_invoice_number, total FROM supplier_invoices")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(
        (status.as_str(), number.as_str(), total),
        ("draft", "INV-77", d("20.00"))
    );
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM journal_entries")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 0, "nothing is posted automatically");
    let buyers: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE user_id = $1 AND kind = 'partner_event'",
    )
    .bind(a.user)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(buyers, 4, "accepted, confirmed, shipped, invoiced");
    drop(tx);

    // A message about an order that was never sent to that supplier is recorded as rejected and creates nothing.
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    let forged = serde_json::json!({ "po_id": Uuid::new_v4(), "po_number": "PO-X", "invoice_number": "F-1", "invoice_date": "2026-03-06", "due_date": "2026-04-05",
        "lines": [{ "line_no": 1, "quantity": "1", "unit_price": "1" }] });
    sqlx::query(
        "INSERT INTO partner_messages (link_key, sender_tenant_id, recipient_tenant_id, kind, payload, sender_doc_id, dedupe_key)
         SELECT link_key, tenant_id, counterparty_tenant_id, 'invoice', $1, gen_random_uuid(), 'forged-1' FROM partner_links WHERE status = 'active'",
    )
    .bind(forged)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(process_inbox(&pool, a.tenant).await.unwrap(), 1);
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    let rejected: i64 =
        sqlx::query_scalar("SELECT count(*) FROM partner_inbox WHERE status = 'rejected'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(rejected, 1);
    let invoices: i64 = sqlx::query_scalar("SELECT count(*) FROM supplier_invoices")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(invoices, 1);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn the_definer_functions_cannot_be_used_to_read_or_act_for_others(pool: PgPool) {
    let (a, b, c) = (
        world(&pool, "buyer").await,
        world(&pool, "supplier").await,
        world(&pool, "stranger").await,
    );
    connect(&pool, &a, &b).await;
    // C holds no token: accept fails the same way whatever it names, even naming A's own supplier record as the party.
    let mut tx = begin_tenant(&pool, c.tenant).await.unwrap();
    let r = sqlx::query("SELECT * FROM partner_accept(repeat('0', 64), $1, $2)")
        .bind(a.supplier)
        .bind(c.user)
        .execute(&mut *tx)
        .await;
    assert_eq!(
        r.unwrap_err()
            .as_database_error()
            .unwrap()
            .code()
            .as_deref(),
        Some("PA001")
    );
    drop(tx);
    // The notification helper is internal; the application role may not call it. The preview returns only name, role, email, expiry.
    let mut tx = begin_tenant(&pool, c.tenant).await.unwrap();
    let r = sqlx::query("SELECT partner_notify_holders($1, 't', 'b', '/x', gen_random_uuid())")
        .bind(a.tenant)
        .execute(&mut *tx)
        .await;
    assert_eq!(
        r.unwrap_err()
            .as_database_error()
            .unwrap()
            .code()
            .as_deref(),
        Some("42501")
    );
    drop(tx);
    // Without a tenant in the transaction there is no one to act as.
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL ROLE atlas_app")
        .execute(&mut *tx)
        .await
        .unwrap();
    let r = sqlx::query("SELECT partner_revoke(gen_random_uuid())")
        .execute(&mut *tx)
        .await;
    assert_eq!(
        r.unwrap_err()
            .as_database_error()
            .unwrap()
            .code()
            .as_deref(),
        Some("42501")
    );
    drop(tx);
    // Accepting for a party that belongs to another organisation is refused by the composite key, and nothing changes.
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    let inv = invite(
        &mut tx,
        &act(a.user),
        PartnerInviteInput {
            kind: "customer".into(),
            party_id: a.customer,
            email: "x@y.test".into(),
        },
        "u",
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin_tenant(&pool, c.tenant).await.unwrap();
    assert!(accept(
        &mut tx,
        &act(c.user),
        &token_of(&inv.path),
        Some(b.supplier)
    )
    .await
    .is_err());
    drop(tx);
    let mut c2 = pool.acquire().await.unwrap();
    assert!(
        preview(&mut c2, &token_of(&inv.path))
            .await
            .unwrap()
            .is_some(),
        "the failed attempt did not use the token"
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn standard_roles_carry_the_partner_permissions(pool: PgPool) {
    let a = world(&pool, "buyer").await;
    sqlx::query("SELECT atlas_seed_standard_roles($1)")
        .bind(a.tenant)
        .execute(&pool)
        .await
        .unwrap();
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT r.name, rp.permission_code FROM role_permissions rp JOIN roles r ON r.id = rp.role_id AND r.tenant_id = rp.tenant_id
         WHERE rp.tenant_id = $1 AND rp.permission_code LIKE 'partner%' ORDER BY 1, 2",
    )
    .bind(a.tenant)
    .fetch_all(&pool)
    .await
    .unwrap();
    let has = |role: &str, code: &str| rows.iter().any(|(r, c)| r == role && c == code);
    for role in ["admin", "buyer", "sales_clerk"] {
        assert!(
            has(role, "partner.write")
                && has(role, "partner_message.send")
                && has(role, "partner.read"),
            "{role}"
        );
    }
    assert!(has("viewer", "partner.read") && !has("viewer", "partner.write"));
    assert!(!has("storekeeper", "partner.write"));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn deleting_an_organisation_revokes_its_partner_links_and_tells_the_other_side(pool: PgPool) {
    let a = world(&pool, "Buyer").await;
    let b = world(&pool, "Seller").await;
    let key = connect(&pool, &a, &b).await;
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    sqlx::query("SELECT organisation_delete()")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let statuses: Vec<String> =
        sqlx::query_scalar("SELECT status FROM partner_links WHERE link_key = $1")
            .bind(key)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(statuses, ["revoked", "revoked"]);
    let told: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_logs WHERE tenant_id = $1 AND action = 'partner.link_revoked_by_counterparty'",
    )
    .bind(b.tenant)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(told, 1);
}
