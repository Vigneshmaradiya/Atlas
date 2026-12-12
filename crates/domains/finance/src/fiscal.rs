//! Fiscal years and the numbering of legal documents (ADR 0056, product plan O2/Q2). Accepted without an accountant's
//! review and with no compliance claim for any country; per-country rules belong to packs.
//!
//! A posting date must fall inside an open fiscal year ([`open_year`]); a legal document takes its number from a per
//! (company, document type, fiscal year) counter *inside the posting transaction* ([`issue`]), so a rolled-back posting
//! never leaves a gap. [`audit`] proves the series are gapless.
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::{DateTime, Datelike, Days, Months, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::bad;

/// What a draft of a legal document carries as its number until it is posted.
pub const PLACEHOLDER: &str = "DRAFT-";

/// The legal series: (table, doc_type, prefix). Order is only for display.
pub const LEGAL: [(&str, &str, &str); 6] = [
    ("customer_invoices", "customer_invoice", "CI"),
    ("customer_invoices", "credit_note", "CN"),
    ("journal_entries", "journal_entry", "JE"),
    ("customer_receipts", "customer_receipt", "RC"),
    ("supplier_payments", "supplier_payment", "PAY"),
    ("supplier_invoices", "supplier_invoice", "SI"),
];

/// A unique placeholder number for a new draft of a legal document. It is not a counter value, so drafts never use up the series.
pub(crate) async fn draft_number(c: &mut PgConnection) -> Result<String, ApiError> {
    Ok(sqlx::query_scalar(
        "SELECT 'DRAFT-' || substr(replace(gen_random_uuid()::text, '-', ''), 1, 12)",
    )
    .fetch_one(c)
    .await?)
}

/// The open fiscal year of `company` that contains `date`, as (id, label). The year row is locked FOR SHARE so a
/// concurrent close waits for this transaction. 409 when there is none or it is closed.
pub(crate) async fn open_year(
    c: &mut PgConnection,
    company: Uuid,
    date: NaiveDate,
) -> Result<(Uuid, String), ApiError> {
    let y: Option<(Uuid, String, String, String)> = sqlx::query_as(
        "SELECT y.id, y.label, y.status, co.name FROM fiscal_years y JOIN companies co ON co.tenant_id = y.tenant_id AND co.id = y.company_id
          WHERE y.company_id = $1 AND $2 BETWEEN y.start_date AND y.end_date FOR SHARE OF y",
    )
    .bind(company)
    .bind(date)
    .fetch_optional(&mut *c)
    .await?;
    match y {
        Some((id, label, status, _)) if status == "open" => Ok((id, label)),
        Some((_, label, _, name)) => Err(ApiError::Conflict(format!(
            "fiscal year {label} of company {name} is closed; {date} cannot be posted into it"
        ))),
        None => {
            let name: Option<String> =
                sqlx::query_scalar("SELECT name FROM companies WHERE id = $1")
                    .bind(company)
                    .fetch_optional(&mut *c)
                    .await?;
            Err(ApiError::Conflict(format!(
                "no fiscal year of company {} covers {date}; create one first",
                name.unwrap_or_else(|| company.to_string())
            )))
        }
    }
}

/// Takes the next number of a series, `<prefix>-<year label>-<sequence>`. The counter row stays locked until the
/// caller's transaction ends.
pub(crate) async fn allocate(
    c: &mut PgConnection,
    company: Uuid,
    doc_type: &str,
    prefix: &str,
    year: Uuid,
) -> Result<String, ApiError> {
    Ok(
        sqlx::query_scalar("SELECT atlas_next_legal_number($1, $2, $3, $4)")
            .bind(company)
            .bind(doc_type)
            .bind(prefix)
            .bind(year)
            .fetch_one(c)
            .await?,
    )
}

/// Issues the number of a legal document being posted. Checks the date's fiscal year; a draft that still holds its
/// placeholder takes its number (and the row is updated), a draft that already had a number before ADR 0056 keeps it.
/// `table` is one of [`LEGAL`]'s tables. Returns the number the document has from now on.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn issue(
    c: &mut PgConnection,
    table: &'static str,
    id: Uuid,
    company: Uuid,
    doc_type: &str,
    prefix: &str,
    date: NaiveDate,
    current: &str,
) -> Result<String, ApiError> {
    let (year, _) = open_year(c, company, date).await?;
    if !current.starts_with(PLACEHOLDER) {
        return Ok(current.to_owned());
    }
    let number = allocate(c, company, doc_type, prefix, year).await?;
    // `table` is one of the static names in LEGAL, never user input.
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "UPDATE {table} SET number = $2 WHERE id = $1"
    )))
    .bind(id)
    .bind(&number)
    .execute(c)
    .await?;
    Ok(number)
}

// ---- Fiscal years ----

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct FiscalYear {
    pub id: Uuid,
    pub company_id: Uuid,
    /// Shown in document numbers, e.g. `2026` or `2026-27`.
    pub label: String,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    /// open or closed.
    pub status: String,
    pub closed_by: Option<Uuid>,
    pub closed_at: Option<DateTime<Utc>>,
    /// Accounting periods inside the year, and how many of them are still open.
    pub periods: i64,
    pub open_periods: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct FiscalYears {
    pub years: Vec<FiscalYear>,
    /// For example a gap between two consecutive years of a company; not an error.
    pub warnings: Vec<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct FiscalYearInput {
    pub company_id: Uuid,
    /// Default: the year of the start date (`2026`), or `2026-27` when the year does not start on 1 January.
    pub label: Option<String>,
    /// Default: the day after the company's latest year ends. Required for its first year.
    pub start_date: Option<NaiveDate>,
    /// Default: one year after the start, less a day.
    pub end_date: Option<NaiveDate>,
}

macro_rules! year_select {
    () => {
        "SELECT y.id, y.company_id, y.label, y.start_date, y.end_date, y.status, y.closed_by, y.closed_at,
                (SELECT count(*) FROM fiscal_periods p WHERE p.tenant_id = y.tenant_id AND p.company_id = y.company_id
                    AND p.start_date <= y.end_date AND p.end_date >= y.start_date) AS periods,
                (SELECT count(*) FROM fiscal_periods p WHERE p.tenant_id = y.tenant_id AND p.company_id = y.company_id
                    AND p.start_date <= y.end_date AND p.end_date >= y.start_date AND p.status = 'open') AS open_periods
           FROM fiscal_years y"
    };
}

/// The default label for a year starting `start` and ending `end`.
pub fn default_label(start: NaiveDate, end: NaiveDate) -> String {
    if start.month() == 1 && start.day() == 1 {
        start.year().to_string()
    } else {
        format!("{}-{:02}", start.year(), end.year() % 100)
    }
}

pub async fn list_years(
    c: &mut PgConnection,
    company_id: Option<Uuid>,
) -> Result<FiscalYears, ApiError> {
    let years: Vec<FiscalYear> = sqlx::query_as(concat!(
        year_select!(),
        " WHERE ($1::uuid IS NULL OR y.company_id = $1) ORDER BY y.company_id, y.start_date"
    ))
    .bind(company_id)
    .fetch_all(&mut *c)
    .await?;
    let mut warnings = Vec::new();
    for w in years.windows(2) {
        if w[0].company_id == w[1].company_id
            && w[0].end_date.checked_add_days(Days::new(1)) != Some(w[1].start_date)
        {
            warnings.push(format!(
                "fiscal years {} and {} are not contiguous ({} to {})",
                w[0].label, w[1].label, w[0].end_date, w[1].start_date
            ));
        }
    }
    Ok(FiscalYears { years, warnings })
}

pub async fn create_year(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: FiscalYearInput,
) -> Result<FiscalYear, ApiError> {
    let start = match input.start_date {
        Some(s) => s,
        None => {
            let last: Option<NaiveDate> =
                sqlx::query_scalar("SELECT max(end_date) FROM fiscal_years WHERE company_id = $1")
                    .bind(input.company_id)
                    .fetch_one(&mut *c)
                    .await?;
            last.and_then(|d| d.checked_add_days(Days::new(1)))
                .ok_or_else(|| {
                    bad("start_date is required for the first fiscal year of a company")
                })?
        }
    };
    let end = match input.end_date {
        Some(e) => e,
        None => start
            .checked_add_months(Months::new(12))
            .and_then(|d| d.pred_opt())
            .ok_or_else(|| bad("end_date is out of range"))?,
    };
    if end < start {
        return Err(bad("end_date must not be before start_date"));
    }
    let label = input
        .label
        .as_deref()
        .map(str::trim)
        .map(str::to_owned)
        .unwrap_or_else(|| default_label(start, end));
    let ok = !label.is_empty()
        && label.len() <= 20
        && label.starts_with(|ch: char| ch.is_ascii_alphanumeric())
        && label
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'));
    if !ok {
        return Err(bad(
            "label is 1-20 letters, digits, '.', '_' or '-' and starts with a letter or digit",
        ));
    }
    let overlap: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM fiscal_years WHERE company_id = $1 AND start_date <= $3 AND end_date >= $2)",
    )
    .bind(input.company_id)
    .bind(start)
    .bind(end)
    .fetch_one(&mut *c)
    .await?;
    if overlap {
        return Err(ApiError::Conflict(
            "the fiscal year overlaps another fiscal year of this company".into(),
        ));
    }
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM fiscal_years WHERE company_id = $1 AND label = $2)",
    )
    .bind(input.company_id)
    .bind(&label)
    .fetch_one(&mut *c)
    .await?;
    if taken {
        return Err(ApiError::Conflict(format!(
            "this company already has a fiscal year {label}"
        )));
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO fiscal_years (tenant_id, company_id, label, start_date, end_date)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4) RETURNING id",
    )
    .bind(input.company_id)
    .bind(&label)
    .bind(start)
    .bind(end)
    .fetch_one(&mut *c)
    .await?;
    // Periods that already exist inside the new year join it.
    sqlx::query(
        "UPDATE fiscal_periods SET fiscal_year_id = $1 WHERE company_id = $2 AND fiscal_year_id IS NULL AND start_date >= $3 AND end_date <= $4",
    )
    .bind(id)
    .bind(input.company_id)
    .bind(start)
    .bind(end)
    .execute(&mut *c)
    .await?;
    actor
        .record(
            c,
            "fiscal_year.created",
            "fiscal_year",
            id,
            json!({ "label": label, "start_date": start, "end_date": end }),
        )
        .await?;
    get_year(c, id).await
}

async fn get_year(c: &mut PgConnection, id: Uuid) -> Result<FiscalYear, ApiError> {
    sqlx::query_as(concat!(year_select!(), " WHERE y.id = $1"))
        .bind(id)
        .fetch_optional(c)
        .await?
        .ok_or(ApiError::NotFound("fiscal year"))
}

async fn set_year(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    close: bool,
) -> Result<FiscalYear, ApiError> {
    // FOR UPDATE queues behind any posting holding the year FOR SHARE, so close and post cannot interleave.
    let y: Option<(Uuid, String, String, NaiveDate, NaiveDate)> = sqlx::query_as(
        "SELECT company_id, label, status, start_date, end_date FROM fiscal_years WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?;
    let (company, label, status, start, end) = y.ok_or(ApiError::NotFound("fiscal year"))?;
    if (status == "closed") == close {
        return Err(ApiError::Conflict(format!(
            "fiscal year {label} is already {status}"
        )));
    }
    if close {
        // The period lock is the one source of truth: a year closes only when every period inside it is closed.
        let open: Vec<String> = sqlx::query_scalar(
            "SELECT name FROM fiscal_periods WHERE company_id = $1 AND start_date <= $3 AND end_date >= $2 AND status = 'open' ORDER BY start_date",
        )
        .bind(company)
        .bind(start)
        .bind(end)
        .fetch_all(&mut *c)
        .await?;
        if !open.is_empty() {
            return Err(ApiError::Conflict(format!(
                "fiscal year {label} cannot be closed while periods are open: {}",
                open.join(", ")
            )));
        }
    }
    sqlx::query(
        "UPDATE fiscal_years SET status = $2, closed_by = $3, closed_at = CASE WHEN $3::uuid IS NULL THEN NULL ELSE now() END WHERE id = $1",
    )
    .bind(id)
    .bind(if close { "closed" } else { "open" })
    .bind(close.then_some(actor.user_id))
    .execute(&mut *c)
    .await?;
    actor
        .record(
            c,
            if close {
                "fiscal_year.closed"
            } else {
                "fiscal_year.reopened"
            },
            "fiscal_year",
            id,
            json!({ "label": label }),
        )
        .await?;
    get_year(c, id).await
}

/// Closes a year: refused while any period inside it is open. Nothing more can be posted into it.
pub async fn close_year(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
) -> Result<FiscalYear, ApiError> {
    set_year(c, actor, id, true).await
}

/// Reopens a closed year (privileged and audited). Its periods stay as they are.
pub async fn reopen_year(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
) -> Result<FiscalYear, ApiError> {
    set_year(c, actor, id, false).await
}

/// Links a new period to the year that contains it. A period that straddles a year boundary is refused. When the company
/// has no year around the period, the year containing its start (from the organisation's fiscal-year start month) is created
/// when the period fits it and nothing overlaps; otherwise the period stays unlinked and posting into it is refused until a
/// fiscal year is created.
/// shortcut: implicit year so existing set-ups keep posting; replace with an explicit setup step when a country pack needs other years.
pub(crate) async fn year_for_new_period(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    company: Uuid,
    start: NaiveDate,
    end: NaiveDate,
) -> Result<Option<Uuid>, ApiError> {
    let overlapping: Vec<(Uuid, NaiveDate, NaiveDate)> = sqlx::query_as(
        "SELECT id, start_date, end_date FROM fiscal_years WHERE company_id = $1 AND start_date <= $3 AND end_date >= $2",
    )
    .bind(company)
    .bind(start)
    .bind(end)
    .fetch_all(&mut *c)
    .await?;
    match overlapping.as_slice() {
        [(id, s, e)] if *s <= start && *e >= end => return Ok(Some(*id)),
        [] => {}
        _ => {
            return Err(bad(
                "the period must fall inside one fiscal year of the company",
            ))
        }
    }
    // The year the period belongs to starts in the organisation's fiscal-year start month (January when none is set up).
    let month: i16 = sqlx::query_scalar("SELECT fiscal_year_start_month FROM tenant_setup")
        .fetch_optional(&mut *c)
        .await?
        .unwrap_or(1);
    let first_year = if start.month() as i16 >= month {
        start.year()
    } else {
        start.year() - 1
    };
    let Some(s) = NaiveDate::from_ymd_opt(first_year, month as u32, 1) else {
        return Ok(None);
    };
    let Some(e) = s
        .checked_add_months(Months::new(12))
        .and_then(|d| d.pred_opt())
    else {
        return Ok(None);
    };
    if end > e {
        return Ok(None);
    }
    let clash: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM fiscal_years WHERE company_id = $1 AND (label = $4 OR (start_date <= $3 AND end_date >= $2)))",
    )
    .bind(company)
    .bind(s)
    .bind(e)
    .bind(default_label(s, e))
    .fetch_one(&mut *c)
    .await?;
    if clash {
        return Ok(None);
    }
    let y = create_year(
        c,
        actor,
        FiscalYearInput {
            company_id: company,
            label: None,
            start_date: Some(s),
            end_date: Some(e),
        },
    )
    .await?;
    Ok(Some(y.id))
}

// ---- Numbering audit ----

/// One legal series in one fiscal year, checked against its documents.
#[derive(Debug, Serialize, ToSchema)]
pub struct SeriesReport {
    pub company_id: Uuid,
    pub company_name: String,
    pub fiscal_year: String,
    pub doc_type: String,
    /// The counter: how many numbers this series has issued.
    pub issued: i64,
    /// Documents found carrying a number of this series.
    pub found: i64,
    /// Sequence numbers from 1 to `issued` that no document carries (at most 50 listed).
    pub missing: Vec<i64>,
    /// Sequence numbers carried by more than one document (at most 50 listed).
    pub duplicates: Vec<i64>,
    /// Numbers above the counter (at most 50 listed).
    pub beyond_counter: Vec<i64>,
    pub ok: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct NumberingReport {
    pub ok: bool,
    pub series: Vec<SeriesReport>,
    /// Posted or voided documents whose number is in the old format (before ADR 0056), per document type. Informational.
    #[schema(value_type = Object)]
    pub legacy: serde_json::Value,
    /// Documents in a legal table that are neither a placeholder, nor a legacy number, nor in a known series.
    pub unrecognised: i64,
}

/// Checks every legal series of a tenant (optionally one company): the numbers parsed from the documents must be exactly
/// 1..N for N = the counter, with no duplicate. Read only. `tenant` is explicit so the owner-role CLI can use it too.
pub async fn audit(
    c: &mut PgConnection,
    tenant: Uuid,
    company: Option<Uuid>,
) -> Result<NumberingReport, ApiError> {
    let years: Vec<(Uuid, String, Uuid, String)> = sqlx::query_as(
        "SELECT y.company_id, co.name, y.id, y.label FROM fiscal_years y JOIN companies co ON co.tenant_id = y.tenant_id AND co.id = y.company_id
          WHERE y.tenant_id = $1 AND ($2::uuid IS NULL OR y.company_id = $2) ORDER BY co.name, y.company_id, y.start_date",
    )
    .bind(tenant)
    .bind(company)
    .fetch_all(&mut *c)
    .await?;
    let mut series = Vec::new();
    for (co, co_name, fy, label) in years {
        for (table, doc_type, prefix) in LEGAL {
            let column = if doc_type == "credit_note" {
                "credit_note_number"
            } else {
                "number"
            };
            // Drafts and legacy numbers never match the anchored pattern. The label is escaped for the regex.
            let pattern = format!(
                "^{}-{}-([0-9]+)$",
                prefix,
                label.replace('.', "\\.").replace('-', "\\-")
            );
            let sql = format!(
                "SELECT substring({column} from $3)::numeric::bigint AS n FROM {table}
                  WHERE tenant_id = $1 AND company_id = $2 AND {column} ~ $3"
            );
            let nums: Vec<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                .bind(tenant)
                .bind(co)
                .bind(&pattern)
                .fetch_all(&mut *c)
                .await?;
            let issued: i64 = sqlx::query_scalar(
                "SELECT last_value FROM document_sequences WHERE tenant_id = $1 AND company_id = $2 AND doc_type = $3 AND fiscal_year_id = $4",
            )
            .bind(tenant)
            .bind(co)
            .bind(doc_type)
            .bind(fy)
            .fetch_optional(&mut *c)
            .await?
            .unwrap_or(0);
            if issued == 0 && nums.is_empty() {
                continue;
            }
            let mut sorted = nums.clone();
            sorted.sort_unstable();
            let present: std::collections::HashSet<i64> = sorted.iter().copied().collect();
            let missing: Vec<i64> = (1..=issued)
                .filter(|n| !present.contains(n))
                .take(50)
                .collect();
            let mut duplicates: Vec<i64> = sorted
                .windows(2)
                .filter(|w| w[0] == w[1])
                .map(|w| w[0])
                .collect();
            duplicates.dedup();
            duplicates.truncate(50);
            let beyond: Vec<i64> = sorted
                .iter()
                .copied()
                .filter(|n| *n > issued || *n < 1)
                .take(50)
                .collect();
            let ok = missing.is_empty() && duplicates.is_empty() && beyond.is_empty();
            series.push(SeriesReport {
                company_id: co,
                company_name: co_name.clone(),
                fiscal_year: label.clone(),
                doc_type: doc_type.to_owned(),
                issued,
                found: nums.len() as i64,
                missing,
                duplicates,
                beyond_counter: beyond,
                ok,
            });
        }
    }
    let mut legacy = serde_json::Map::new();
    let mut unrecognised = 0_i64;
    for (table, doc_type, prefix) in LEGAL {
        if doc_type == "credit_note" {
            continue;
        }
        // Old format `PREFIX-000001`: counted, not an exception. Anything else outside DRAFT-/new format is unrecognised.
        let (old, odd): (i64, i64) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FILTER (WHERE number ~ ('^' || $3 || '-[0-9]+$')),
                    count(*) FILTER (WHERE number NOT LIKE 'DRAFT-%' AND number !~ ('^' || $3 || '-[0-9]+$') AND number !~ ('^' || $3 || '-[A-Za-z0-9._-]+-[0-9]+$'))
               FROM {table} WHERE tenant_id = $1 AND ($2::uuid IS NULL OR company_id = $2)"
        )))
        .bind(tenant)
        .bind(company)
        .bind(prefix)
        .fetch_one(&mut *c)
        .await?;
        legacy.insert(doc_type.to_owned(), json!(old));
        unrecognised += odd;
    }
    Ok(NumberingReport {
        ok: series.iter().all(|s| s.ok),
        series,
        legacy: serde_json::Value::Object(legacy),
        unrecognised,
    })
}
