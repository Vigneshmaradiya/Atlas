use atlas_audit::Actor;
use atlas_currency::ecb;
use atlas_currency::*;
use atlas_database::begin_tenant;
use atlas_errors::ApiError;
use rust_decimal::Decimal;
use sqlx::PgPool;
use std::str::FromStr;
use uuid::Uuid;

const FIXTURE: &str = include_str!("fixtures/frankfurter-latest.json");

fn d(s: &str) -> Decimal {
    Decimal::from_str(s).unwrap()
}
fn date(s: &str) -> NaiveDate {
    s.parse().unwrap()
}

struct W {
    tenant: Uuid,
    user: Uuid,
    company: Uuid,
}

fn act(user: Uuid) -> Actor<'static> {
    Actor {
        user_id: user,
        request_id: "t",
    }
}

async fn world(pool: &PgPool, name: &str) -> W {
    let tenant: Uuid = sqlx::query_scalar("INSERT INTO tenants (name) VALUES ($1) RETURNING id")
        .bind(name)
        .fetch_one(pool)
        .await
        .unwrap();
    let user: Uuid = sqlx::query_scalar(
        "INSERT INTO users (tenant_id, issuer, subject) VALUES ($1, 'iss', $2) RETURNING id",
    )
    .bind(tenant)
    .bind(format!("{name}-u"))
    .fetch_one(pool)
    .await
    .unwrap();
    let mut tx = begin_tenant(pool, tenant).await.unwrap();
    let co = atlas_organisation::create_company(
        &mut tx,
        &act(user),
        atlas_organisation::NewCompany { name: "Co".into() },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    W {
        tenant,
        user,
        company: co.id,
    }
}

async fn add(
    pool: &PgPool,
    w: &W,
    from: &str,
    to: &str,
    rate: &str,
    on: &str,
) -> Result<Rate, ApiError> {
    let mut tx = begin_tenant(pool, w.tenant).await.unwrap();
    let r = add_rate(
        &mut tx,
        &act(w.user),
        RateInput {
            from_currency: from.into(),
            to_currency: to.into(),
            rate: d(rate),
            rate_date: date(on),
        },
        date("2026-12-13"),
    )
    .await?;
    tx.commit().await.unwrap();
    Ok(r)
}

fn is_422(e: &ApiError) -> bool {
    matches!(e, ApiError::Validation(_))
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn the_catalogue_knows_minor_units(pool: PgPool) {
    let w = world(&pool, "cat").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let all = list_currencies(&mut tx).await.unwrap();
    assert!(all.len() > 140, "{} currencies", all.len());
    let units = |c: &str| all.iter().find(|x| x.code == c).map(|x| x.minor_units);
    assert_eq!(units("JPY"), Some(0));
    assert_eq!(units("KWD"), Some(3));
    assert_eq!(units("EUR"), Some(2));
    assert_eq!(units("HUF"), Some(2));
    assert_eq!(
        units("BGN"),
        None,
        "withdrawn when Bulgaria joined the euro"
    );
    assert_eq!(all.iter().find(|x| x.code == "EUR").unwrap().symbol, "€");
    // The catalogue is read-only for the application role.
    assert!(sqlx::query("DELETE FROM currencies WHERE code = 'EUR'")
        .execute(&mut *tx)
        .await
        .is_err());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_new_company_has_a_base_currency_that_validates(pool: PgPool) {
    let w = world(&pool, "base").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert_eq!(base_currency(&mut tx, w.company).await.unwrap(), "INR");
    assert!(is_422(
        &set_base_currency(&mut tx, &act(w.user), w.company, "XXX")
            .await
            .unwrap_err()
    ));
    assert_eq!(
        set_base_currency(&mut tx, &act(w.user), w.company, " eur ")
            .await
            .unwrap(),
        "EUR"
    );
    assert_eq!(base_currency(&mut tx, w.company).await.unwrap(), "EUR");
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn conversion_rounds_once_to_the_target_minor_units(pool: PgPool) {
    let w = world(&pool, "round").await;
    add(&pool, &w, "USD", "JPY", "143.5", "2026-12-10")
        .await
        .unwrap();
    add(&pool, &w, "EUR", "KWD", "0.3", "2026-12-10")
        .await
        .unwrap();
    add(&pool, &w, "EUR", "USD", "1.0825", "2026-12-10")
        .await
        .unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let day = date("2026-12-12");
    // JPY has no minor units.
    let c = convert(&mut tx, d("100"), "USD", "JPY", day, &[])
        .await
        .unwrap();
    assert_eq!(c.converted, d("14350"));
    let c = convert(&mut tx, d("0.01"), "USD", "JPY", day, &[])
        .await
        .unwrap();
    assert_eq!(c.converted, d("1")); // 1.435 -> 1
    let c = convert(&mut tx, d("0.004"), "USD", "JPY", day, &[])
        .await
        .unwrap();
    assert_eq!(c.converted, d("1")); // 0.574 -> 1
                                     // KWD has three: 1.005 * 0.3 = 0.3015 -> 0.302 (half away from zero).
    let c = convert(&mut tx, d("1.005"), "EUR", "KWD", day, &[])
        .await
        .unwrap();
    assert_eq!(c.converted, d("0.302"));
    // EUR has two: 1 * 1.0825 = 1.0825 -> 1.08; 0.5 * 1.0825 -> 0.54 (0.54125); negative amounts round away from zero too.
    let c = convert(&mut tx, d("1"), "EUR", "USD", day, &[])
        .await
        .unwrap();
    assert_eq!(c.converted, d("1.08"));
    let c = convert(&mut tx, d("-2.31"), "EUR", "USD", day, &[])
        .await
        .unwrap();
    assert_eq!(c.converted, d("-2.50")); // 2.500575 -> 2.50
    assert_eq!(round_to(d("0.125"), 2), d("0.13"));
    assert_eq!(round_to(d("-0.125"), 2), d("-0.13"));
    // The same currency is the identity.
    let c = convert(&mut tx, d("12.34"), "EUR", "EUR", day, &[])
        .await
        .unwrap();
    assert_eq!(
        (c.rate, c.converted, c.path.as_str()),
        (Decimal::ONE, d("12.34"), "same")
    );
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn inverse_and_triangulated_rates(pool: PgPool) {
    let w = world(&pool, "tri").await;
    // The recorded ECB payload gives EUR -> USD and EUR -> INR; nothing else is stored.
    let parsed = ecb::parse(FIXTURE).unwrap();
    {
        let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
        let out = ecb::apply(&mut tx, Some((w.user, "t")), Ok(parsed.clone()))
            .await
            .unwrap();
        assert_eq!(out.status, "ok");
        assert_eq!(out.stored, 29);
        tx.commit().await.unwrap();
    }
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let day = date("2026-12-12"); // a Saturday: the Friday rate is the newest on or before
                                  // Inverse of EUR -> USD.
    let q = lookup(&mut tx, "USD", "EUR", day, &[]).await.unwrap();
    assert_eq!(q.path, "inverse");
    assert_eq!(q.rate, Decimal::ONE / d("1.082"));
    assert_eq!(q.rate_date, date("2026-12-11"));
    // USD -> INR has no direct rate: through EUR it is 100.004 / 1.082, in full precision.
    let q = lookup(&mut tx, "USD", "INR", day, &[]).await.unwrap();
    assert_eq!(q.path, "via EUR");
    assert_eq!(q.rate, Decimal::ONE / d("1.082") * d("100.004"));
    let c = convert(&mut tx, d("100"), "USD", "INR", day, &[])
        .await
        .unwrap();
    assert_eq!(c.converted, d("9242.51")); // 100 * 92.42513...
                                           // Through the company base when it is named first.
    let q = lookup(&mut tx, "USD", "GBP", day, &["INR"]).await.unwrap();
    assert_eq!(q.path, "via EUR"); // INR has no leg to GBP... EUR does
                                   // A rate dated after the document date does not count.
    let err = lookup(&mut tx, "USD", "INR", date("2026-12-10"), &[])
        .await
        .unwrap_err();
    assert!(is_422(&err));
    assert!(err
        .to_string()
        .contains("no exchange rate from USD to INR on or before 2026-12-10"));
    // A currency nobody has a rate for.
    assert!(is_422(
        &lookup(&mut tx, "AED", "INR", day, &[]).await.unwrap_err()
    ));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn the_newest_row_of_a_day_wins_and_a_direct_rate_beats_an_older_inverse(pool: PgPool) {
    let w = world(&pool, "latest").await;
    add(&pool, &w, "USD", "INR", "83", "2026-12-10")
        .await
        .unwrap();
    add(&pool, &w, "USD", "INR", "84", "2026-12-10")
        .await
        .unwrap(); // a correction the same day
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let q = lookup(&mut tx, "USD", "INR", date("2026-12-10"), &[])
        .await
        .unwrap();
    assert_eq!((q.rate, q.path.as_str()), (d("84"), "direct"));
    drop(tx);
    // A newer inverse beats an older direct one.
    add(&pool, &w, "INR", "USD", "0.0125", "2026-12-11")
        .await
        .unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let q = lookup(&mut tx, "USD", "INR", date("2026-12-12"), &[])
        .await
        .unwrap();
    assert_eq!(
        (q.path.as_str(), q.rate),
        ("inverse", Decimal::ONE / d("0.0125"))
    );
    // On the earlier day the direct one is all there is.
    let q = lookup(&mut tx, "USD", "INR", date("2026-12-10"), &[])
        .await
        .unwrap();
    assert_eq!(q.rate, d("84"));
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn rates_are_append_only_and_isolated_per_tenant(pool: PgPool) {
    let a = world(&pool, "ta").await;
    let b = world(&pool, "tb").await;
    let r = add(&pool, &a, "USD", "INR", "83", "2026-12-10")
        .await
        .unwrap();
    // Nobody changes or deletes a row, not even the owner of the transaction.
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    assert!(
        sqlx::query("UPDATE exchange_rates SET rate = 1 WHERE id = $1")
            .bind(r.id)
            .execute(&mut *tx)
            .await
            .is_err()
    );
    let mut tx = begin_tenant(&pool, a.tenant).await.unwrap();
    assert!(sqlx::query("DELETE FROM exchange_rates WHERE id = $1")
        .bind(r.id)
        .execute(&mut *tx)
        .await
        .is_err());
    // Even the table owner is stopped by the trigger.
    assert!(sqlx::query("DELETE FROM exchange_rates")
        .execute(&pool)
        .await
        .is_err());
    // The other tenant sees nothing and cannot use it.
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert!(list_rates(
        &mut tx,
        &RateFilter {
            from_currency: None,
            to_currency: None,
            date_from: None,
            date_to: None,
            limit: None
        }
    )
    .await
    .unwrap()
    .is_empty());
    assert!(is_422(
        &lookup(&mut tx, "USD", "INR", date("2026-12-12"), &[])
            .await
            .unwrap_err()
    ));
    // A row cannot be written for another tenant.
    let mut tx = begin_tenant(&pool, b.tenant).await.unwrap();
    assert!(sqlx::query(
        "INSERT INTO exchange_rates (tenant_id, from_currency, to_currency, rate, rate_date, source, created_by)
         VALUES ($1, 'USD', 'INR', 1, '2026-12-10', 'manual', $2)"
    )
    .bind(a.tenant)
    .bind(a.user)
    .execute(&mut *tx)
    .await
    .is_err());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn bad_rates_are_rejected(pool: PgPool) {
    let w = world(&pool, "bad").await;
    for (from, to, rate, on) in [
        ("USD", "USD", "1", "2026-12-10"),
        ("USD", "ZZZ", "1", "2026-12-10"),
        ("USD", "INR", "0", "2026-12-10"),
        ("USD", "INR", "-1", "2026-12-10"),
        ("USD", "INR", "0.0000001", "2026-12-10"),
        ("USD", "INR", "100000001", "2026-12-10"),
        ("USD", "INR", "1.12345678901", "2026-12-10"),
        ("USD", "INR", "83", "2026-12-20"),
    ] {
        let e = add(&pool, &w, from, to, rate, on).await.unwrap_err();
        assert!(is_422(&e), "{from} {to} {rate} {on}: {e:?}");
    }
    add(&pool, &w, "USD", "INR", "83.1234567891", "2026-12-14")
        .await
        .unwrap(); // tomorrow is allowed, 10 places too
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn a_document_takes_one_in_base_and_a_looked_up_rate_otherwise(pool: PgPool) {
    let w = world(&pool, "doc").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    let day = date("2026-12-12");
    // Base currency: 1, an explicit rate must also be 1.
    assert_eq!(
        document_rate(&mut tx, w.company, "INR", day, None)
            .await
            .unwrap(),
        Decimal::ONE
    );
    assert!(is_422(
        &document_rate(&mut tx, w.company, "INR", day, Some(d("2")))
            .await
            .unwrap_err()
    ));
    // Foreign with no rate: a clear 422, never a silent 1.
    let e = document_rate(&mut tx, w.company, "USD", day, None)
        .await
        .unwrap_err();
    assert!(is_422(&e) && e.to_string().contains("no exchange rate"));
    drop(tx);
    add(&pool, &w, "USD", "INR", "83.456", "2026-12-11")
        .await
        .unwrap();
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert_eq!(
        document_rate(&mut tx, w.company, "USD", day, None)
            .await
            .unwrap(),
        d("83.456")
    );
    // A typed rate wins, but only inside the sane range.
    assert_eq!(
        document_rate(&mut tx, w.company, "USD", day, Some(d("84")))
            .await
            .unwrap(),
        d("84")
    );
    assert!(is_422(
        &document_rate(&mut tx, w.company, "USD", day, Some(d("0")))
            .await
            .unwrap_err()
    ));
    assert!(check_postable_rate("USD", "INR", Decimal::ONE).is_err());
    assert!(check_postable_rate("INR", "INR", Decimal::ONE).is_ok());
    assert!(check_postable_rate("USD", "INR", d("83")).is_ok());
}

#[sqlx::test(migrations = "../../../database/migrations")]
async fn the_ecb_payload_is_stored_once_and_the_status_is_recorded(pool: PgPool) {
    let w = world(&pool, "ecb").await;
    let mut tx = begin_tenant(&pool, w.tenant).await.unwrap();
    assert!(
        !get_settings(&mut tx).await.unwrap().auto_update,
        "off by default"
    );
    assert!(!ecb::due(&mut tx, date("2026-12-13")).await.unwrap());
    set_auto_update(&mut tx, &act(w.user), true).await.unwrap();
    assert!(ecb::due(&mut tx, date("2026-12-13")).await.unwrap());
    let parsed = ecb::parse(FIXTURE).unwrap();
    let out = ecb::apply(&mut tx, None, Ok(parsed.clone())).await.unwrap();
    assert_eq!((out.status.as_str(), out.stored), ("ok", 29));
    // Fetching the same day again stores nothing new.
    let again = ecb::apply(&mut tx, None, Ok(parsed)).await.unwrap();
    assert_eq!(again.stored, 0);
    let s = get_settings(&mut tx).await.unwrap();
    assert_eq!(s.last_status.as_deref(), Some("ok"));
    assert_eq!(s.last_rate_date, Some(date("2026-12-11")));
    assert!(s.auto_update);
    // Rows are marked as automatic: source ecb, nobody typed them.
    let r: (String, Option<Uuid>) =
        sqlx::query_as("SELECT source, created_by FROM exchange_rates WHERE to_currency = 'GBP'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(r, ("ecb".to_string(), None));
    // Not due again today (UTC) once it worked.
    assert!(!ecb::due(&mut tx, chrono_today()).await.unwrap());
    // A failure is recorded and visible, and keeps the last good date.
    let fail = ecb::apply(
        &mut tx,
        None,
        Err("could not reach the rate service".into()),
    )
    .await
    .unwrap();
    assert_eq!(fail.status, "error");
    let s = get_settings(&mut tx).await.unwrap();
    assert_eq!(s.last_status.as_deref(), Some("error"));
    assert_eq!(
        s.last_message.as_deref(),
        Some("could not reach the rate service")
    );
    assert_eq!(s.last_rate_date, Some(date("2026-12-11")));
}

fn chrono_today() -> NaiveDate {
    today()
}

#[test]
fn the_recorded_ecb_payload_parses_exactly() {
    let p = ecb::parse(FIXTURE).unwrap();
    assert_eq!(p.date, date("2026-12-11"));
    assert_eq!(p.rates.len(), 29);
    let get = |c: &str| p.rates.iter().find(|r| r.0 == c).unwrap().1;
    // Numbers are read from the text, not through binary floats.
    assert_eq!(get("GBP"), d("0.83505"));
    assert_eq!(get("INR"), d("100.004"));
    assert_eq!(get("IDR"), d("19898.95"));
    assert_eq!(get("USD"), d("1.082"));
    assert!(p.rates.iter().all(|r| r.0 != "EUR"));
}

#[test]
fn bad_payloads_are_rejected_whole() {
    let ok = |rates: &str| {
        format!(r#"{{"amount":1.0,"base":"EUR","date":"2026-12-11","rates":{{{rates}}}}}"#)
    };
    assert!(ecb::parse(&ok(r#""USD":1.08"#)).is_ok());
    for (what, body) in [
        ("zero", ok(r#""USD":0"#)),
        ("negative", ok(r#""USD":-1.2"#)),
        ("too small", ok(r#""USD":0.0000001"#)),
        ("too large", ok(r#""USD":1e12"#)),
        ("a string", ok(r#""USD":"1.08""#)),
        ("null", ok(r#""USD":null"#)),
        ("bad code", ok(r#""usd":1.08"#)),
        ("pivot itself", ok(r#""EUR":1.0"#)),
        ("one bad among good", ok(r#""USD":1.08,"GBP":0"#)),
        ("no rates", ok("")),
        ("not json", "<html>".to_string()),
        (
            "wrong base",
            r#"{"base":"USD","date":"2026-12-11","rates":{"EUR":0.9}}"#.to_string(),
        ),
        (
            "no date",
            r#"{"base":"EUR","rates":{"USD":1.08}}"#.to_string(),
        ),
        (
            "bad date",
            r#"{"base":"EUR","date":"soon","rates":{"USD":1.08}}"#.to_string(),
        ),
        (
            "ancient date",
            r#"{"base":"EUR","date":"1980-01-01","rates":{"USD":1.08}}"#.to_string(),
        ),
    ] {
        assert!(ecb::parse(&body).is_err(), "{what} should be rejected");
    }
}
