use atlas_audit::Actor;
use atlas_controlling::*;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_finance::journal::{self, EntryInput, LineInput};
use atlas_finance::{AccountPatch, PeriodInput};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use sqlx::PgPool;
use std::str::FromStr;
use uuid::Uuid;

struct W {
    tenant: Uuid,
    company: Uuid,
    alice: Uuid,
    bob: Uuid,
}

fn d(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}
fn date(s: &str) -> NaiveDate {
    s.parse().unwrap()
}
fn act(id: Uuid) -> Actor<'static> {
    Actor {
        user_id: id,
        request_id: "t",
    }
}

/// A tenant with two users and a company with the template chart and an open period for 2026 (committed).
async fn world(pool: &PgPool, name: &str) -> W {
    let tenant: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap();
    let mut users = Vec::new();
    for s in ["alice", "bob"] {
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
    atlas_finance::apply_template(&mut tx, &a, co.id)
        .await
        .unwrap();
    atlas_finance::create_period(
        &mut tx,
        &a,
        PeriodInput {
            company_id: co.id,
            name: "2026".into(),
            start_date: date("2026-01-01"),
            end_date: date("2026-12-31"),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    W {
        tenant,
        company: co.id,
        alice: users[0],
        bob: users[1],
    }
}

async fn account(pool: &PgPool, w: &W, code: &str) -> Uuid {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    atlas_finance::list_accounts(&mut tx, Some(w.company))
        .await
        .unwrap()
        .into_iter()
        .find(|a| a.code == code)
        .unwrap()
        .id
}

async fn cc(pool: &PgPool, w: &W, code: &str, parent: Option<Uuid>) -> CostCentre {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let c = create_cost_centre(
        &mut tx,
        &act(w.alice),
        CostCentreInput {
            company_id: w.company,
            code: code.into(),
            name: format!("CC {code}"),
            parent_id: parent,
            responsible_user_id: Some(w.alice),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    c
}

fn line(account_id: Uuid, debit: &str, credit: &str, cost_centre_id: Option<Uuid>) -> LineInput {
    LineInput {
        account_id,
        debit: d(debit),
        credit: d(credit),
        description: None,
        cost_centre_id,
    }
}

/// Alice drafts and Bob posts an expense of `amount` on 5200 for cost centre `cc_id` against cash.
async fn spend(pool: &PgPool, w: &W, cc_id: Uuid, amount: &str) {
    let (cash, opex) = (
        account(pool, w, "1100").await,
        account(pool, w, "5200").await,
    );
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let e = journal::create(
        &mut tx,
        &act(w.alice),
        EntryInput {
            company_id: w.company,
            entry_date: date("2026-03-10"),
            currency: "EUR".into(),
            memo: None,
            lines: vec![
                line(opex, amount, "0", Some(cc_id)),
                line(cash, "0", amount, None),
            ],
        },
    )
    .await
    .unwrap();
    journal::post(&mut tx, &act(w.bob), e.header.id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn hierarchy_cycles_are_refused(pool: PgPool) {
    let w = world(&pool, "A").await;
    let a = cc(&pool, &w, "A", None).await;
    let b = cc(&pool, &w, "B", Some(a.id)).await;
    let c = cc(&pool, &w, "C", Some(b.id)).await;
    let update = |parent| CostCentreUpdate {
        name: "x".into(),
        parent_id: parent,
        responsible_user_id: None,
        active: true,
    };
    for target in [a.id, c.id] {
        // A under C (a loop of three) and A under itself.
        let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
        let err = update_cost_centre(&mut tx, &act(w.alice), a.id, update(Some(target)))
            .await
            .unwrap_err();
        assert!(
            matches!(&err, ApiError::Validation(m) if m.contains("ancestor")),
            "{err}"
        );
    }
    // The trigger backstops the service.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let err = sqlx::query("UPDATE cost_centres SET parent_id = $2 WHERE id = $1")
        .bind(a.id)
        .bind(c.id)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("ancestor"), "{err}");
    // A legal move works.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let moved = update_cost_centre(&mut tx, &act(w.alice), c.id, update(Some(a.id)))
        .await
        .unwrap();
    assert_eq!(moved.parent_id, Some(a.id));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn required_cost_centre_is_enforced(pool: PgPool) {
    let w = world(&pool, "A").await;
    let (cash, opex, sales) = (
        account(&pool, &w, "1100").await,
        account(&pool, &w, "5200").await,
        account(&pool, &w, "4100").await,
    );
    let k = cc(&pool, &w, "K", None).await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    // Only an expense account may carry the flag.
    let err = atlas_finance::update_account(
        &mut tx,
        &act(w.alice),
        sales,
        AccountPatch {
            name: None,
            active: None,
            requires_cost_centre: Some(true),
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(err, ApiError::Validation(_)), "{err}");
    drop(tx);
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    atlas_finance::update_account(
        &mut tx,
        &act(w.alice),
        opex,
        AccountPatch {
            name: None,
            active: None,
            requires_cost_centre: Some(true),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let input = |cost| EntryInput {
        company_id: w.company,
        entry_date: date("2026-03-10"),
        currency: "EUR".into(),
        memo: None,
        lines: vec![line(opex, "10", "0", cost), line(cash, "0", "10", None)],
    };
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let err = journal::create(&mut tx, &act(w.alice), input(None))
        .await
        .unwrap_err();
    assert!(
        matches!(&err, ApiError::Validation(m) if m.contains("requires a cost centre")),
        "{err}"
    );
    drop(tx);
    // The database says the same when the service is skipped.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO journal_entries (tenant_id, company_id, number, entry_date, currency, created_by)
         VALUES ($1, $2, 'X-1', '2026-03-10', 'EUR', $3) RETURNING id",
    )
    .bind(w.tenant).bind(w.company).bind(w.alice).fetch_one(&mut *tx).await.unwrap();
    let err = sqlx::query("INSERT INTO journal_lines (tenant_id, entry_id, line_no, account_id, debit, credit) VALUES ($1, $2, 1, $3, 10, 0)")
        .bind(w.tenant).bind(id).bind(opex).execute(&mut *tx).await.unwrap_err();
    assert!(err.to_string().contains("requires a cost centre"), "{err}");
    drop(tx);
    // With a cost centre it is accepted; an inactive one is refused.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    journal::create(&mut tx, &act(w.alice), input(Some(k.id)))
        .await
        .unwrap();
    update_cost_centre(
        &mut tx,
        &act(w.alice),
        k.id,
        CostCentreUpdate {
            name: "K".into(),
            parent_id: None,
            responsible_user_id: None,
            active: false,
        },
    )
    .await
    .unwrap();
    let err = journal::create(&mut tx, &act(w.alice), input(Some(k.id)))
        .await
        .unwrap_err();
    assert!(
        matches!(&err, ApiError::Validation(m) if m.contains("inactive")),
        "{err}"
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn report_rolls_up_the_hierarchy(pool: PgPool) {
    let w = world(&pool, "A").await;
    let top = cc(&pool, &w, "TOP", None).await;
    let a = cc(&pool, &w, "A", Some(top.id)).await;
    let b = cc(&pool, &w, "B", Some(top.id)).await;
    spend(&pool, &w, a.id, "100").await;
    spend(&pool, &w, b.id, "50").await;
    spend(&pool, &w, top.id, "10").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let r = cost_centre_report(
        &mut tx,
        &ReportParams {
            company_id: w.company,
            from: date("2026-01-01"),
            to: date("2026-12-31"),
        },
    )
    .await
    .unwrap();
    assert_eq!(r.rows.len(), 3);
    let row = |code: &str| r.rollup.iter().find(|x| x.code == code).unwrap();
    assert_eq!(
        (row("A").own_debit, row("A").rolled_debit),
        (d("100"), d("100"))
    );
    assert_eq!(
        (row("TOP").own_debit, row("TOP").rolled_debit),
        (d("10"), d("160"))
    );
    // A range with no entries is empty.
    let r = cost_centre_report(
        &mut tx,
        &ReportParams {
            company_id: w.company,
            from: date("2025-01-01"),
            to: date("2025-12-31"),
        },
    )
    .await
    .unwrap();
    assert!(r.rows.is_empty() && r.rollup.is_empty());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn budgets_are_versioned_and_variance_uses_the_current_one(pool: PgPool) {
    let w = world(&pool, "A").await;
    let k = cc(&pool, &w, "K", None).await;
    let (group, opex) = (
        account(&pool, &w, "5000").await,
        account(&pool, &w, "5200").await,
    );
    spend(&pool, &w, k.id, "100").await;
    let budget = |amount: &str, account_id| BudgetInput {
        company_id: w.company,
        cost_centre_id: k.id,
        fiscal_year: 2026,
        currency: "EUR".into(),
        note: None,
        lines: vec![BudgetLineInput {
            account_id,
            amount: d(amount),
        }],
    };
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let v1 = create_budget(&mut tx, &act(w.alice), budget("1000", group))
        .await
        .unwrap();
    let v2 = create_budget(&mut tx, &act(w.alice), budget("60", opex))
        .await
        .unwrap();
    assert_eq!((v1.header.version, v2.header.version), (1, 2));
    assert_eq!(
        list_budgets(&mut tx, &BudgetFilter::default())
            .await
            .unwrap()
            .len(),
        2
    );
    let rows = variance_report(
        &mut tx,
        &VarianceParams {
            company_id: w.company,
            fiscal_year: 2026,
            cost_centre_id: None,
            from: None,
            to: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (
            rows[0].version,
            rows[0].budget,
            rows[0].actual,
            rows[0].variance
        ),
        (2, d("60"), d("100"), d("-40"))
    );
    // Version 1 budgeted the header account: its actual covers the descendants.
    let v3 = create_budget(&mut tx, &act(w.alice), budget("1000", group))
        .await
        .unwrap();
    let rows = variance_report(
        &mut tx,
        &VarianceParams {
            company_id: w.company,
            fiscal_year: 2026,
            cost_centre_id: Some(k.id),
            from: None,
            to: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (rows[0].version, rows[0].actual, rows[0].variance),
        (v3.header.version, d("100"), d("900"))
    );
    // Budgets cannot be edited or deleted.
    for sql in [
        "UPDATE budgets SET note = 'x'",
        "DELETE FROM budgets",
        "UPDATE budget_lines SET amount = 1",
        "DELETE FROM budget_lines",
    ] {
        let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
        assert!(sqlx::query(sql).execute(&mut *tx).await.is_err(), "{sql}");
    }
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn tenants_cannot_see_or_use_each_others_controlling_data(pool: PgPool) {
    let a = world(&pool, "A").await;
    let b = world(&pool, "B").await;
    let k = cc(&pool, &a, "K", None).await;
    let opex = account(&pool, &a, "5200").await;
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert!(list_cost_centres(&mut tx, None).await.unwrap().is_empty());
    let err = create_budget(
        &mut tx,
        &act(b.alice),
        BudgetInput {
            company_id: b.company,
            cost_centre_id: k.id,
            fiscal_year: 2026,
            currency: "EUR".into(),
            note: None,
            lines: vec![BudgetLineInput {
                account_id: opex,
                amount: d("1"),
            }],
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(err, ApiError::Validation(_)), "{err}");
    drop(tx);
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    let err = update_cost_centre(
        &mut tx,
        &act(b.alice),
        k.id,
        CostCentreUpdate {
            name: "x".into(),
            parent_id: None,
            responsible_user_id: None,
            active: true,
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(err, ApiError::NotFound(_)), "{err}");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn variance_prorates_the_budget_to_the_period_and_drills_to_the_lines(pool: PgPool) {
    let w = world(&pool, "A").await;
    let (k, other) = (
        cc(&pool, &w, "K", None).await,
        cc(&pool, &w, "O", None).await,
    );
    let (group, opex) = (
        account(&pool, &w, "5000").await,
        account(&pool, &w, "5200").await,
    );
    spend(&pool, &w, k.id, "100").await; // 10 March 2026
    spend(&pool, &w, other.id, "40").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    create_budget(
        &mut tx,
        &act(w.alice),
        BudgetInput {
            company_id: w.company,
            cost_centre_id: k.id,
            fiscal_year: 2026,
            currency: "EUR".into(),
            note: None,
            lines: vec![BudgetLineInput {
                account_id: opex,
                amount: d("1200"),
            }],
        },
    )
    .await
    .unwrap();
    // (period, budget, actual, variance, variance %)
    let cases = [
        (None, None, "1200", "100", "1100", Some("91.67")),
        (
            Some("2026-03-01"),
            Some("2026-03-31"),
            "100",
            "100",
            "0",
            Some("0.00"),
        ),
        (
            Some("2026-01-01"),
            Some("2026-01-31"),
            "100",
            "0",
            "100",
            Some("100.00"),
        ),
        // 15 of March's 31 days: 1200 / 12 * 15 / 31 = 48.3871; spent 100.
        (
            Some("2026-03-01"),
            Some("2026-03-15"),
            "48.3871",
            "100",
            "-51.6129",
            Some("-106.67"),
        ),
        // February whole (100) and 14 of March's 31 days (45.1613); 100 spent on 10 March.
        (
            Some("2026-02-01"),
            Some("2026-03-14"),
            "145.1613",
            "100",
            "45.1613",
            Some("31.11"),
        ),
    ];
    for (from, to, budget, actual, variance, pct) in cases {
        let rows = run(&mut tx, &w, from, to).await.unwrap();
        assert_eq!(rows.len(), 1);
        let r = &rows[0];
        assert_eq!(
            (
                r.annual_budget,
                r.budget,
                r.actual,
                r.variance,
                r.variance_pct
            ),
            (d("1200"), d(budget), d(actual), d(variance), pct.map(d)),
            "{from:?} {to:?}"
        );
    }
    // Outside the year, or backwards, is refused.
    assert!(run(&mut tx, &w, Some("2025-12-01"), Some("2026-01-31"))
        .await
        .is_err());
    assert!(run(&mut tx, &w, Some("2026-05-01"), Some("2026-04-30"))
        .await
        .is_err());
    // A budget of 0 has no percentage.
    create_budget(
        &mut tx,
        &act(w.alice),
        BudgetInput {
            company_id: w.company,
            cost_centre_id: k.id,
            fiscal_year: 2026,
            currency: "EUR".into(),
            note: None,
            lines: vec![BudgetLineInput {
                account_id: group,
                amount: d("0"),
            }],
        },
    )
    .await
    .unwrap();
    let rows = variance_report(
        &mut tx,
        &VarianceParams {
            company_id: w.company,
            fiscal_year: 2026,
            cost_centre_id: None,
            from: None,
            to: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (rows[0].budget, rows[0].variance, rows[0].variance_pct),
        (d("0"), d("-100"), None)
    );

    // The drill-down reads base-currency entries only.
    sqlx::query("UPDATE companies SET base_currency = 'EUR' WHERE id = $1")
        .bind(w.company)
        .execute(&mut *tx)
        .await
        .unwrap();
    // Drill-down: the header account on this cost centre lists only its 100 line, not the other centre's 40.
    use atlas_finance::statements::{account_lines, AccountLinesParams};
    let lines = |cost_centre_id| AccountLinesParams {
        company_id: w.company,
        account_id: group,
        from: date("2026-01-01"),
        to: date("2026-12-31"),
        cost_centre_id,
    };
    let own = account_lines(&mut tx, &lines(Some(k.id))).await.unwrap();
    assert_eq!(own.lines.len(), 1);
    assert_eq!(own.lines[0].debit, d("100"));
    assert_eq!(
        account_lines(&mut tx, &lines(None))
            .await
            .unwrap()
            .lines
            .len(),
        2
    );
}

async fn run(
    tx: &mut sqlx::PgConnection,
    w: &W,
    from: Option<&str>,
    to: Option<&str>,
) -> Result<Vec<VarianceRow>, ApiError> {
    variance_report(
        tx,
        &VarianceParams {
            company_id: w.company,
            fiscal_year: 2026,
            cost_centre_id: None,
            from: from.map(date),
            to: to.map(date),
        },
    )
    .await
}
