use atlas_audit::Actor;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use atlas_finance::journal::*;
use atlas_finance::*;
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
    period: Uuid,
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

/// A tenant with two users, a company with the template chart and an open period for January 2026 (committed).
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
    apply_template(&mut tx, &a, co.id).await.unwrap();
    let p = create_period(
        &mut tx,
        &a,
        PeriodInput {
            company_id: co.id,
            name: "2026-01".into(),
            start_date: date("2026-01-01"),
            end_date: date("2026-01-31"),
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
        period: p.id,
    }
}

async fn account(pool: &PgPool, w: &W, code: &str) -> Uuid {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    list_accounts(&mut tx, Some(w.company))
        .await
        .unwrap()
        .into_iter()
        .find(|a| a.code == code)
        .unwrap()
        .id
}

fn line(account_id: Uuid, debit: &str, credit: &str) -> LineInput {
    LineInput {
        account_id,
        debit: d(debit),
        credit: d(credit),
        description: None,
        cost_centre_id: None,
    }
}

fn entry(w: &W, day: &str, lines: Vec<LineInput>) -> EntryInput {
    EntryInput {
        company_id: w.company,
        entry_date: date(day),
        currency: "EUR".into(),
        memo: None,
        lines,
    }
}

/// Alice writes a cash/sales entry of `amount` on `day`; returns its id (draft, committed).
async fn draft(pool: &PgPool, w: &W, day: &str, amount: &str) -> Uuid {
    let (cash, sales) = (
        account(pool, w, "1100").await,
        account(pool, w, "4100").await,
    );
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let e = create(
        &mut tx,
        &act(w.alice),
        entry(
            w,
            day,
            vec![line(cash, amount, "0"), line(sales, "0", amount)],
        ),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    e.header.id
}

async fn post_as(pool: &PgPool, w: &W, user: Uuid, id: Uuid) -> Result<Entry, ApiError> {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let e = post(&mut tx, &act(user), id).await?;
    tx.commit().await.unwrap();
    Ok(e)
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn unbalanced_entries_are_refused_by_the_database(pool: PgPool) {
    let w = world(&pool, "A").await;
    let (cash, sales) = (
        account(&pool, &w, "1100").await,
        account(&pool, &w, "4100").await,
    );
    // The service refuses first.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let err = create(
        &mut tx,
        &act(w.alice),
        entry(
            &w,
            "2026-01-05",
            vec![line(cash, "10", "0"), line(sales, "0", "5")],
        ),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, ApiError::Validation(_)));
    drop(tx);
    // Straight SQL skips the service: the deferred trigger refuses at commit.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO journal_entries (tenant_id, company_id, number, entry_date, currency, created_by)
         VALUES ($1, $2, 'X-1', '2026-01-05', 'EUR', $3) RETURNING id",
    )
    .bind(w.tenant).bind(w.company).bind(w.alice).fetch_one(&mut *tx).await.unwrap();
    for (n, acc, dr, cr) in [(1, cash, "10", "0"), (2, sales, "0", "5")] {
        sqlx::query("INSERT INTO journal_lines (tenant_id, entry_id, line_no, account_id, debit, credit) VALUES ($1, $2, $3, $4, $5::numeric, $6::numeric)")
            .bind(w.tenant).bind(id).bind(n).bind(acc).bind(dr).bind(cr).execute(&mut *tx).await.unwrap();
    }
    let err = tx.commit().await.unwrap_err();
    assert!(err.to_string().contains("not balanced"), "{err}");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn header_accounts_take_no_postings(pool: PgPool) {
    let w = world(&pool, "A").await;
    let (header, sales) = (
        account(&pool, &w, "1000").await,
        account(&pool, &w, "4100").await,
    );
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let err = create(
        &mut tx,
        &act(w.alice),
        entry(
            &w,
            "2026-01-05",
            vec![line(header, "10", "0"), line(sales, "0", "10")],
        ),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(&err, ApiError::Validation(m) if m.contains("header account")),
        "{err}"
    );
    drop(tx);
    // And the database says the same when the service is bypassed.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO journal_entries (tenant_id, company_id, number, entry_date, currency, created_by)
         VALUES ($1, $2, 'X-1', '2026-01-05', 'EUR', $3) RETURNING id",
    )
    .bind(w.tenant).bind(w.company).bind(w.alice).fetch_one(&mut *tx).await.unwrap();
    let err = sqlx::query("INSERT INTO journal_lines (tenant_id, entry_id, line_no, account_id, debit, credit) VALUES ($1, $2, 1, $3, 10, 0)")
        .bind(w.tenant).bind(id).bind(header).execute(&mut *tx).await.unwrap_err();
    assert!(err.to_string().contains("header account"), "{err}");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn creator_cannot_post_and_posted_entries_are_immutable(pool: PgPool) {
    let w = world(&pool, "A").await;
    let id = draft(&pool, &w, "2026-01-10", "100").await;
    let err = post_as(&pool, &w, w.alice, id).await.unwrap_err();
    assert!(matches!(err, ApiError::Conflict(_)), "{err}");
    let e = post_as(&pool, &w, w.bob, id).await.unwrap();
    assert_eq!(e.header.status, "posted");
    assert_eq!(e.header.period_id, Some(w.period));
    assert!(matches!(
        post_as(&pool, &w, w.bob, id).await.unwrap_err(),
        ApiError::Conflict(_)
    ));

    // The database refuses edits and deletes of a posted entry and any change to its lines.
    for sql in [
        "UPDATE journal_entries SET status = 'draft' WHERE id = $1",
        "DELETE FROM journal_entries WHERE id = $1",
        "UPDATE journal_lines SET debit = 1 WHERE entry_id = $1",
        "DELETE FROM journal_lines WHERE entry_id = $1",
        "INSERT INTO journal_lines (tenant_id, entry_id, line_no, account_id, debit, credit) SELECT tenant_id, entry_id, 9, account_id, 1, 0 FROM journal_lines WHERE entry_id = $1 LIMIT 1",
    ] {
        let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
        assert!(sqlx::query(sql).bind(id).execute(&mut *tx).await.is_err(), "{sql}");
    }
    // Segregation holds in the database too: the creator as poster violates the CHECK.
    let id2 = draft(&pool, &w, "2026-01-11", "5").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(sqlx::query("UPDATE journal_entries SET status = 'posted', period_id = $2, posted_by = created_by, posted_at = now() WHERE id = $1")
        .bind(id2).bind(w.period).execute(&mut *tx).await.is_err());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn closed_periods_refuse_postings_and_reopening_is_audited(pool: PgPool) {
    let w = world(&pool, "A").await;
    let id = draft(&pool, &w, "2026-01-10", "100").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let p = close_period(&mut tx, &act(w.bob), w.period).await.unwrap();
    assert_eq!(p.status, "closed");
    assert!(matches!(
        close_period(&mut tx, &act(w.bob), w.period)
            .await
            .unwrap_err(),
        ApiError::Conflict(_)
    ));
    tx.commit().await.unwrap();

    let err = post_as(&pool, &w, w.bob, id).await.unwrap_err();
    assert!(
        matches!(&err, ApiError::Conflict(m) if m.contains("closed")),
        "{err}"
    );
    // A date with no period at all is refused too.
    let late = draft(&pool, &w, "2026-03-01", "1").await;
    assert!(matches!(
        post_as(&pool, &w, w.bob, late).await.unwrap_err(),
        ApiError::Conflict(_)
    ));
    // The database refuses it as well when the service is bypassed.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(sqlx::query("UPDATE journal_entries SET status = 'posted', period_id = $2, posted_by = $3, posted_at = now() WHERE id = $1")
        .bind(id).bind(w.period).bind(w.bob).execute(&mut *tx).await.is_err());
    drop(tx);

    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    reopen_period(&mut tx, &act(w.bob), w.period).await.unwrap();
    tx.commit().await.unwrap();
    post_as(&pool, &w, w.bob, id).await.unwrap();
    let actions: Vec<String> = sqlx::query_scalar("SELECT action FROM audit_logs WHERE entity_type = 'fiscal_period' AND action <> 'fiscal_period.created' ORDER BY created_at")
        .fetch_all(&pool).await.unwrap();
    assert_eq!(actions, ["fiscal_period.closed", "fiscal_period.reopened"]);
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn reversal_links_the_original_and_lands_in_the_open_period(pool: PgPool) {
    let w = world(&pool, "A").await;
    let id = draft(&pool, &w, "2026-01-10", "100").await;
    // Not posted yet: nothing to reverse.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(matches!(
        reverse(&mut tx, &act(w.bob), id, ReverseInput { entry_date: None })
            .await
            .unwrap_err(),
        ApiError::Conflict(_)
    ));
    drop(tx);
    post_as(&pool, &w, w.bob, id).await.unwrap();
    // January closes, February is open: the reversal goes to February.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    close_period(&mut tx, &act(w.bob), w.period).await.unwrap();
    let feb = create_period(
        &mut tx,
        &act(w.bob),
        PeriodInput {
            company_id: w.company,
            name: "2026-02".into(),
            start_date: date("2026-02-01"),
            end_date: date("2026-02-28"),
        },
    )
    .await
    .unwrap();
    let rev = reverse(
        &mut tx,
        &act(w.bob),
        id,
        ReverseInput {
            entry_date: Some(date("2026-02-03")),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(rev.header.reverses_id, Some(id));
    assert_eq!(rev.header.status, "draft");
    assert_eq!(
        (rev.lines[0].debit, rev.lines[0].credit),
        (d("0"), d("100"))
    );

    // Its creator cannot post it; someone else can, and it lands in February, leaving January untouched.
    assert!(matches!(
        post_as(&pool, &w, w.bob, rev.header.id).await.unwrap_err(),
        ApiError::Conflict(_)
    ));
    let posted = post_as(&pool, &w, w.alice, rev.header.id).await.unwrap();
    assert_eq!(posted.header.period_id, Some(feb.id));
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let original = get(&mut tx, id).await.unwrap();
    assert_eq!(original.header.reversed_by_id, Some(rev.header.id));
    assert_eq!(original.header.period_id, Some(w.period));
    // Reversed once, and a reversal is not itself reversed.
    assert!(matches!(
        reverse(&mut tx, &act(w.bob), id, ReverseInput { entry_date: None })
            .await
            .unwrap_err(),
        ApiError::Conflict(_)
    ));
    assert!(matches!(
        reverse(
            &mut tx,
            &act(w.bob),
            rev.header.id,
            ReverseInput { entry_date: None }
        )
        .await
        .unwrap_err(),
        ApiError::Conflict(_)
    ));
    // Over both months the account nets to zero.
    let tb = trial_balance(
        &mut tx,
        &TrialBalanceParams {
            company_id: w.company,
            from: date("2026-01-01"),
            to: date("2026-02-28"),
        },
    )
    .await
    .unwrap();
    assert!(tb.rows.iter().all(|r| r.debit == r.credit));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn trial_balance_sums_posted_lines_per_account_and_range(pool: PgPool) {
    let w = world(&pool, "A").await;
    let (a, b, c) = (
        draft(&pool, &w, "2026-01-05", "100.50").await,
        draft(&pool, &w, "2026-01-20", "20").await,
        draft(&pool, &w, "2026-01-25", "7").await,
    );
    post_as(&pool, &w, w.bob, a).await.unwrap();
    post_as(&pool, &w, w.bob, b).await.unwrap();
    // c stays a draft and must not count.
    let _ = c;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let all = trial_balance(
        &mut tx,
        &TrialBalanceParams {
            company_id: w.company,
            from: date("2026-01-01"),
            to: date("2026-01-31"),
        },
    )
    .await
    .unwrap();
    assert_eq!(all.rows.len(), 2);
    assert_eq!(
        (
            all.rows[0].code.as_str(),
            all.rows[0].debit,
            all.rows[0].credit
        ),
        ("1100", d("120.50"), d("0"))
    );
    assert_eq!(
        (
            all.rows[1].code.as_str(),
            all.rows[1].debit,
            all.rows[1].credit
        ),
        ("4100", d("0"), d("120.50"))
    );
    assert_eq!(all.totals.len(), 1);
    assert_eq!(
        (all.totals[0].debit, all.totals[0].credit),
        (d("120.50"), d("120.50"))
    );
    let early = trial_balance(
        &mut tx,
        &TrialBalanceParams {
            company_id: w.company,
            from: date("2026-01-01"),
            to: date("2026-01-10"),
        },
    )
    .await
    .unwrap();
    assert_eq!(early.totals[0].debit, d("100.50"));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn tenants_cannot_see_each_others_finance_data(pool: PgPool) {
    let a = world(&pool, "A").await;
    let b = world(&pool, "B").await;
    let id = draft(&pool, &a, "2026-01-10", "100").await;
    post_as(&pool, &a, a.bob, id).await.unwrap();
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert!(matches!(
        get(&mut tx, id).await.unwrap_err(),
        ApiError::NotFound(_)
    ));
    assert!(list_accounts(&mut tx, Some(a.company))
        .await
        .unwrap()
        .is_empty());
    assert!(list_periods(&mut tx, Some(a.company))
        .await
        .unwrap()
        .is_empty());
    assert_eq!(
        list(
            &mut tx,
            &ListParams {
                company_id: Some(a.company),
                ..Default::default()
            }
        )
        .await
        .unwrap()
        .total,
        0
    );
    let tb = trial_balance(
        &mut tx,
        &TrialBalanceParams {
            company_id: a.company,
            from: date("2026-01-01"),
            to: date("2026-12-31"),
        },
    )
    .await
    .unwrap();
    assert!(tb.rows.is_empty());
    // Posting into tenant A's company from tenant B is refused by the FK/RLS, not silently accepted.
    let cash = account(&pool, &a, "1100").await;
    assert!(create(
        &mut tx,
        &act(b.alice),
        entry(
            &a,
            "2026-01-05",
            vec![line(cash, "1", "0"), line(cash, "0", "1")]
        )
    )
    .await
    .is_err());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn template_applies_once_and_accounts_validate(pool: PgPool) {
    let w = world(&pool, "A").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(matches!(
        apply_template(&mut tx, &act(w.alice), w.company)
            .await
            .unwrap_err(),
        ApiError::Conflict(_)
    ));
    let header = account_in(&mut tx, "1000").await;
    let leaf = account_in(&mut tx, "1100").await;
    let input = |code: &str, parent| AccountInput {
        company_id: w.company,
        code: code.into(),
        name: "X".into(),
        account_type: "asset".into(),
        postable: true,
        parent_id: parent,
        requires_cost_centre: false,
    };
    assert!(
        create_account(&mut tx, &act(w.alice), input("1110", Some(header)))
            .await
            .is_ok()
    );
    assert!(matches!(
        create_account(&mut tx, &act(w.alice), input("1120", Some(leaf)))
            .await
            .unwrap_err(),
        ApiError::Validation(_)
    ));
    let bad_type = AccountInput {
        account_type: "other".into(),
        ..input("9", None)
    };
    assert!(matches!(
        create_account(&mut tx, &act(w.alice), bad_type)
            .await
            .unwrap_err(),
        ApiError::Validation(_)
    ));
}

async fn account_in(tx: &mut sqlx::PgConnection, code: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM accounts WHERE code = $1")
        .bind(code)
        .fetch_one(tx)
        .await
        .unwrap()
}

/// Posts one entry of arbitrary lines in `currency` (alice drafts, bob posts).
async fn post_lines(pool: &PgPool, w: &W, day: &str, currency: &str, lines: Vec<LineInput>) {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let mut e = entry(w, day, lines);
    e.currency = currency.into();
    let id = create(&mut tx, &act(w.alice), e).await.unwrap().header.id;
    tx.commit().await.unwrap();
    post_as(pool, w, w.bob, id).await.unwrap();
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn statements_tie_to_the_trial_balance_and_the_sheet_balances(pool: PgPool) {
    use atlas_finance::statements::*;
    let w = world(&pool, "A").await;
    sqlx::query("UPDATE companies SET base_currency = 'EUR' WHERE id = $1")
        .bind(w.company)
        .execute(&pool)
        .await
        .unwrap();
    let (cash, recv, equity, sales, cogs, opex) = (
        account(&pool, &w, "1100").await,
        account(&pool, &w, "1200").await,
        account(&pool, &w, "3100").await,
        account(&pool, &w, "4100").await,
        account(&pool, &w, "5100").await,
        account(&pool, &w, "5200").await,
    );
    // Capital 1000; sales 300 on credit; cost of goods 120 and rent 30 paid in cash. A draft and a USD entry must not count.
    post_lines(
        &pool,
        &w,
        "2026-01-02",
        "EUR",
        vec![line(cash, "1000", "0"), line(equity, "0", "1000")],
    )
    .await;
    post_lines(
        &pool,
        &w,
        "2026-01-10",
        "EUR",
        vec![line(recv, "300", "0"), line(sales, "0", "300")],
    )
    .await;
    post_lines(
        &pool,
        &w,
        "2026-01-15",
        "EUR",
        vec![line(cogs, "120", "0"), line(cash, "0", "120")],
    )
    .await;
    post_lines(
        &pool,
        &w,
        "2026-01-20",
        "EUR",
        vec![line(opex, "30.50", "0"), line(cash, "0", "30.50")],
    )
    .await;
    post_lines(
        &pool,
        &w,
        "2026-01-25",
        "USD",
        vec![line(cash, "999", "0"), line(sales, "0", "999")],
    )
    .await;
    draft(&pool, &w, "2026-01-26", "77").await;

    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let pl = profit_loss(
        &mut tx,
        &ProfitLossParams {
            company_id: w.company,
            from: date("2026-01-01"),
            to: date("2026-01-31"),
            compare_from: Some(date("2026-01-01")),
            compare_to: Some(date("2026-01-12")),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (pl.revenue.amount, pl.expenses.amount, pl.net_result.amount),
        (d("300"), d("150.50"), d("149.50"))
    );
    assert_eq!(
        pl.net_result.compare,
        Some(d("300")),
        "comparison period holds only the sale"
    );
    assert_eq!(pl.excluded_entries, 1);

    // The net result is the credit-side of income less the debit-side of expenses of the trial balance.
    let tb = trial_balance(
        &mut tx,
        &TrialBalanceParams {
            company_id: w.company,
            from: date("2026-01-01"),
            to: date("2026-01-31"),
        },
    )
    .await
    .unwrap();
    let net: Decimal = tb
        .rows
        .iter()
        .filter(|r| r.currency == "EUR")
        .map(|r| match r.account_type.as_str() {
            "income" => r.credit - r.debit,
            "expense" => r.credit - r.debit,
            _ => Decimal::ZERO,
        })
        .sum();
    assert_eq!(net, pl.net_result.amount);

    let bs = balance_sheet(
        &mut tx,
        &BalanceSheetParams {
            company_id: w.company,
            as_of: date("2026-01-31"),
            compare_as_of: Some(date("2026-01-05")),
        },
    )
    .await
    .unwrap();
    assert_eq!(
        (bs.assets.amount, bs.liabilities.amount, bs.equity.amount),
        (d("1149.50"), d("0"), d("1149.50"))
    );
    assert_eq!(bs.result_to_date.amount, d("149.50"));
    assert_eq!(bs.difference.amount, d("0"));
    assert_eq!(
        (bs.assets.compare, bs.difference.compare),
        (Some(d("1000")), Some(d("0")))
    );

    // Drill-down: cash lines, opening before the 10th, running balance ends at the sheet figure.
    let al = account_lines(
        &mut tx,
        &AccountLinesParams {
            company_id: w.company,
            account_id: cash,
            from: date("2026-01-10"),
            to: date("2026-01-31"),
            cost_centre_id: None,
        },
    )
    .await
    .unwrap();
    assert_eq!((al.opening, al.lines.len()), (d("1000"), 2));
    assert_eq!(al.lines.last().unwrap().balance, d("849.50"));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn cash_flow_reconciles_opening_plus_movement_to_closing(pool: PgPool) {
    use atlas_finance::statements::*;
    let w = world(&pool, "A").await;
    sqlx::query("UPDATE companies SET base_currency = 'EUR' WHERE id = $1")
        .bind(w.company)
        .execute(&pool)
        .await
        .unwrap();
    let (cash, recv, equity, sales, cogs, opex) = (
        account(&pool, &w, "1100").await,
        account(&pool, &w, "1200").await,
        account(&pool, &w, "3100").await,
        account(&pool, &w, "4100").await,
        account(&pool, &w, "5100").await,
        account(&pool, &w, "5200").await,
    );
    let params = |from: &str, to: &str, cmp: Option<(&str, &str)>| CashFlowParams {
        company_id: w.company,
        from: date(from),
        to: date(to),
        compare_from: cmp.map(|c| date(c.0)),
        compare_to: cmp.map(|c| date(c.1)),
    };
    // No cash account chosen yet: refused with a message that says where to choose it.
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let err = cash_flow(&mut tx, &params("2026-01-01", "2026-01-31", None))
        .await
        .unwrap_err();
    assert!(
        matches!(&err, ApiError::Validation(m) if m.contains("Finance settings")),
        "{err}"
    );
    drop(tx);
    sqlx::query("INSERT INTO finance_account_settings (tenant_id, company_id, bank_account_id, updated_by) VALUES ($1, $2, $3, $4)")
        .bind(w.tenant)
        .bind(w.company)
        .bind(cash)
        .bind(w.alice)
        .execute(&pool)
        .await
        .unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    create_period(
        &mut tx,
        &act(w.alice),
        PeriodInput {
            company_id: w.company,
            name: "2025-12".into(),
            start_date: date("2025-12-01"),
            end_date: date("2025-12-31"),
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // December's capital 500 is opening cash. This year: capital 1000, a sale of 300 on credit, goods 120 and rent 30.50 paid in
    // cash. A USD entry is left out, as on the other statements.
    post_lines(
        &pool,
        &w,
        "2025-12-20",
        "EUR",
        vec![line(cash, "500", "0"), line(equity, "0", "500")],
    )
    .await;
    post_lines(
        &pool,
        &w,
        "2026-01-02",
        "EUR",
        vec![line(cash, "1000", "0"), line(equity, "0", "1000")],
    )
    .await;
    post_lines(
        &pool,
        &w,
        "2026-01-10",
        "EUR",
        vec![line(recv, "300", "0"), line(sales, "0", "300")],
    )
    .await;
    post_lines(
        &pool,
        &w,
        "2026-01-15",
        "EUR",
        vec![line(cogs, "120", "0"), line(cash, "0", "120")],
    )
    .await;
    post_lines(
        &pool,
        &w,
        "2026-01-20",
        "EUR",
        vec![line(opex, "30.50", "0"), line(cash, "0", "30.50")],
    )
    .await;
    post_lines(
        &pool,
        &w,
        "2026-01-25",
        "USD",
        vec![line(cash, "999", "0"), line(sales, "0", "999")],
    )
    .await;
    draft(&pool, &w, "2026-01-26", "77").await;

    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let cf = cash_flow(
        &mut tx,
        &params(
            "2026-01-01",
            "2026-01-31",
            Some(("2026-01-01", "2026-01-12")),
        ),
    )
    .await
    .unwrap();
    // Operating: result 149.50 less the 300 still owed by customers = -150.50. Financing: the 1000 capital. Net 849.50.
    let f = |a: Figure| (a.amount, a.compare);
    assert_eq!(f(cf.net_result), (d("149.50"), Some(d("300"))));
    assert_eq!(f(cf.assets), (d("-300"), Some(d("-300"))));
    assert_eq!(f(cf.operating), (d("-150.50"), Some(d("0"))));
    assert_eq!(f(cf.financing), (d("1000"), Some(d("1000"))));
    assert_eq!(f(cf.net_movement), (d("849.50"), Some(d("1000"))));
    assert_eq!(f(cf.opening_cash), (d("500"), Some(d("500"))));
    assert_eq!(f(cf.closing_cash), (d("1349.50"), Some(d("1500"))));
    assert_eq!(f(cf.difference), (d("0"), Some(d("0"))));
    assert_eq!(cf.excluded_entries, 1);
    // Cash itself is not a line; receivables and capital are, each as its effect on cash.
    assert!(cf.accounts.iter().all(|a| a.account_id != cash));
    let effect = |id| {
        cf.accounts
            .iter()
            .find(|a| a.account_id == id)
            .unwrap()
            .figure
            .amount
    };
    assert_eq!((effect(recv), effect(equity)), (d("-300"), d("1000")));
    // The closing cash is the balance sheet's cash at the end date.
    let bs = balance_sheet(
        &mut tx,
        &BalanceSheetParams {
            company_id: w.company,
            as_of: date("2026-01-31"),
            compare_as_of: None,
        },
    )
    .await
    .unwrap();
    let bs_cash = bs
        .accounts
        .iter()
        .find(|a| a.account_id == cash)
        .unwrap()
        .figure
        .amount;
    assert_eq!(bs_cash, cf.closing_cash.amount);
    // Backwards and half comparisons are refused.
    assert!(
        cash_flow(&mut tx, &params("2026-02-01", "2026-01-01", None))
            .await
            .is_err()
    );
    let mut half = params("2026-01-01", "2026-01-31", None);
    half.compare_from = Some(date("2025-01-01"));
    assert!(cash_flow(&mut tx, &half).await.is_err());
}
