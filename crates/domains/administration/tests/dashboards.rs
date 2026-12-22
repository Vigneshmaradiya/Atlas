use atlas_administration::dashboards::{self, DashboardInput};
use atlas_administration::reports::ReportRequest;
use atlas_administration::saved_reports::{self, SavedReportInput};
use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use sqlx::PgPool;
use std::collections::HashSet;
use uuid::Uuid;

fn perms() -> HashSet<String> {
    ["report.read", "report.write", "purchase_order.read"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

fn report(name: &str) -> SavedReportInput {
    SavedReportInput {
        name: name.into(),
        chart_type: "bar".into(),
        shared: false,
        definition: ReportRequest {
            dataset: "purchase_orders".into(),
            dimensions: vec!["supplier".into()],
            measures: vec!["spend".into()],
            filters: vec![],
            sort: vec![],
            limit: None,
        },
    }
}

fn input(name: &str, role: Option<Uuid>, reports: &[Uuid]) -> DashboardInput {
    DashboardInput {
        name: name.into(),
        shared_role_id: role,
        report_ids: reports.to_vec(),
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn dashboards_are_private_until_shared_with_a_role_and_only_the_owner_edits(pool: PgPool) {
    let t: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ('A') RETURNING id")
        .fetch_one(&pool)
        .await
        .unwrap();
    let mut users = vec![];
    for s in ["owner", "member", "outsider"] {
        users.push(sqlx::query_scalar::<_, Uuid>("INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', $2) RETURNING id").bind(t).bind(s).fetch_one(&pool).await.unwrap());
    }
    let (o, m, x) = (users[0], users[1], users[2]);
    let role: Uuid = sqlx::query_scalar(
        "INSERT INTO roles (tenant_id, name) VALUES ($1, 'Buyers') RETURNING id",
    )
    .bind(t)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO user_roles (tenant_id, user_id, role_id) VALUES ($1, $2, $3)")
        .bind(t)
        .bind(m)
        .bind(role)
        .execute(&pool)
        .await
        .unwrap();
    let (ao, am) = (
        Actor {
            user_id: o,
            request_id: "t",
        },
        Actor {
            user_id: m,
            request_id: "t",
        },
    );
    let p = perms();
    let mut tx = begin_tenant(&pool, t).await.unwrap();
    let r1 = saved_reports::save(&mut tx, &ao, &p, None, report("Spend"))
        .await
        .unwrap();
    let d = dashboards::save(&mut tx, &ao, &p, None, input("Buying", None, &[r1.id]))
        .await
        .unwrap();
    assert_eq!((d.dashboard.tiles, d.tiles.len()), (1, 1));
    let id2 = d.dashboard.id;
    // Private: invisible to others, who cannot open, home, edit, tile or delete it.
    assert!(dashboards::list(&mut tx, &p, m).await.unwrap().is_empty());
    assert!(matches!(
        dashboards::get(&mut tx, &p, m, id2).await,
        Err(ApiError::NotFound(_))
    ));
    assert!(matches!(
        dashboards::set_home(&mut tx, &p, m, id2, true).await,
        Err(ApiError::NotFound(_))
    ));
    assert!(matches!(
        dashboards::delete(&mut tx, &am, &p, id2).await,
        Err(ApiError::NotFound(_))
    ));
    assert!(matches!(
        dashboards::add_tile(&mut tx, &am, &p, id2, r1.id).await,
        Err(ApiError::NotFound(_))
    ));
    // The member cannot tile someone else's unshared report.
    assert!(matches!(
        dashboards::save(&mut tx, &am, &p, None, input("Mine", None, &[r1.id])).await,
        Err(ApiError::NotFound(_))
    ));
    // Shared with a role: its members open it and set it as Home; people outside the role still cannot.
    dashboards::save(
        &mut tx,
        &ao,
        &p,
        Some(id2),
        input("Buying", Some(role), &[r1.id]),
    )
    .await
    .unwrap();
    let seen = dashboards::list(&mut tx, &p, m).await.unwrap();
    assert_eq!(
        (
            seen.len(),
            seen[0].mine,
            seen[0].shared_role_name.as_deref()
        ),
        (1, false, Some("Buyers"))
    );
    assert!(dashboards::list(&mut tx, &p, x).await.unwrap().is_empty());
    assert!(matches!(
        dashboards::set_home(&mut tx, &p, x, id2, true).await,
        Err(ApiError::NotFound(_))
    ));
    dashboards::set_home(&mut tx, &p, m, id2, true)
        .await
        .unwrap();
    assert_eq!(
        dashboards::home(&mut tx, &p, m)
            .await
            .unwrap()
            .unwrap()
            .tiles
            .len(),
        1
    );
    assert!(dashboards::home(&mut tx, &p, o).await.unwrap().is_none());
    // Without report.read nothing is listed; without report.write nothing is saved.
    let none = HashSet::new();
    assert!(matches!(
        dashboards::list(&mut tx, &none, o).await,
        Err(ApiError::Forbidden)
    ));
    let read_only: HashSet<String> = ["report.read".to_string()].into();
    assert!(matches!(
        dashboards::save(&mut tx, &ao, &read_only, None, input("Z", None, &[])).await,
        Err(ApiError::Forbidden)
    ));
    // Removing the role from the share hides it from the member and their Home falls back to nothing.
    dashboards::save(&mut tx, &ao, &p, Some(id2), input("Buying", None, &[r1.id]))
        .await
        .unwrap();
    assert!(dashboards::home(&mut tx, &p, m).await.unwrap().is_none());
    // At most 12 tiles; deleting a dashboard is audited.
    let many: Vec<Uuid> = vec![r1.id; 13];
    assert!(matches!(
        dashboards::save(&mut tx, &ao, &p, None, input("Many", None, &many)).await,
        Err(ApiError::Validation(_))
    ));
    dashboards::delete(&mut tx, &ao, &p, id2).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_logs WHERE action IN ('dashboard.create','dashboard.update','dashboard.delete')").fetch_one(&mut *tx).await.unwrap();
    assert!(n >= 4);
    // Name is unique per owner (last: a failed statement aborts the transaction).
    dashboards::save(&mut tx, &ao, &p, None, input("Again", None, &[]))
        .await
        .unwrap();
    assert!(matches!(
        dashboards::save(&mut tx, &ao, &p, None, input("Again", None, &[])).await,
        Err(ApiError::Conflict(_))
    ));
}
