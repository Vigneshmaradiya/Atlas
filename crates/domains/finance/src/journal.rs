//! Journal entries: a draft is written balanced, a different person posts it, and after that it never changes.
//! A mistake is corrected by a reversing entry that links the original (ADR 0024).
use crate::bad;
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Deserialize, ToSchema)]
pub struct LineInput {
    pub account_id: Uuid,
    /// At most 4 decimal places. A string, e.g. `"100.00"`. Exactly one of debit and credit is above 0.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "100.00")]
    pub debit: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String, example = "0")]
    pub credit: Decimal,
    /// Up to 200 characters.
    pub description: Option<String>,
    /// An active cost centre of the same company; required when the account requires one (ADR 0035).
    #[serde(default)]
    pub cost_centre_id: Option<Uuid>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct EntryInput {
    pub company_id: Uuid,
    pub entry_date: NaiveDate,
    /// Three capital letters, e.g. `EUR`. One currency for the whole entry.
    pub currency: String,
    /// Up to 200 characters.
    pub memo: Option<String>,
    /// At least two lines; debits must equal credits.
    pub lines: Vec<LineInput>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ReverseInput {
    /// Date of the reversing entry; default today. It posts into the period covering this date, never into a closed one.
    pub entry_date: Option<NaiveDate>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct EntryHeader {
    pub id: Uuid,
    pub company_id: Uuid,
    pub number: String,
    /// draft or posted.
    pub status: String,
    pub entry_date: NaiveDate,
    pub currency: String,
    pub memo: Option<String>,
    /// The posted entry this one reverses.
    pub reverses_id: Option<Uuid>,
    /// The entry that reversed this one, once there is one.
    pub reversed_by_id: Option<Uuid>,
    pub period_id: Option<Uuid>,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub total: Decimal,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub posted_by: Option<Uuid>,
    pub posted_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct EntryLine {
    pub line_no: i32,
    pub account_id: Uuid,
    pub account_code: String,
    pub account_name: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub debit: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub credit: Decimal,
    pub description: Option<String>,
    pub cost_centre_id: Option<Uuid>,
    pub cost_centre_code: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Entry {
    pub header: EntryHeader,
    pub lines: Vec<EntryLine>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct EntryPage {
    pub items: Vec<EntryHeader>,
    /// All entries matching the filters, ignoring paging.
    pub total: i64,
    pub limit: i64,
    pub offset: i64,
}

#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListParams {
    pub company_id: Option<Uuid>,
    /// draft or posted.
    pub status: Option<String>,
    /// 1-200, default 25.
    pub limit: Option<i64>,
    /// Default 0.
    pub offset: Option<i64>,
}

macro_rules! select {
    () => {
        "SELECT e.id, e.company_id, e.number, e.status, e.entry_date, e.currency, e.memo, e.reverses_id,
        (SELECT r.id FROM journal_entries r WHERE r.tenant_id = e.tenant_id AND r.reverses_id = e.id) AS reversed_by_id,
        e.period_id, (SELECT COALESCE(sum(l.debit), 0) FROM journal_lines l WHERE l.tenant_id = e.tenant_id AND l.entry_id = e.id) AS total,
        e.created_by, e.created_at, e.posted_by, e.posted_at
   FROM journal_entries e"
    };
}

/// Validates the lines and writes header and lines. The database re-checks balance at commit.
pub(crate) async fn insert_entry(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: &EntryInput,
    reverses: Option<Uuid>,
    created_by: Uuid,
) -> Result<Uuid, ApiError> {
    insert_entry_with(c, actor, input, reverses, created_by, false).await
}

/// [`insert_entry`] with the `system_generated` flag, which only the stock posting engine sets (ADR 0041): such an
/// entry is posted by the person who created it, in the same transaction, and is never a draft anyone else could see.
pub(crate) async fn insert_entry_with(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: &EntryInput,
    reverses: Option<Uuid>,
    created_by: Uuid,
    system_generated: bool,
) -> Result<Uuid, ApiError> {
    let currency = input.currency.trim();
    if currency.len() != 3 || !currency.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(bad("currency must be three capital letters"));
    }
    let memo = input
        .memo
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty());
    if memo.is_some_and(|m| m.chars().count() > 200) {
        return Err(bad("memo is at most 200 characters"));
    }
    if input.lines.len() < 2 {
        return Err(bad("an entry needs at least two lines"));
    }
    let limit = Decimal::from(1_000_000_000_000_i64);
    let (mut debits, mut credits) = (Decimal::ZERO, Decimal::ZERO);
    for (i, l) in input.lines.iter().enumerate() {
        let n = i + 1;
        if l.debit.is_sign_negative() || l.credit.is_sign_negative() {
            return Err(bad(format!("line {n}: amounts cannot be negative")));
        }
        if l.debit.is_zero() == l.credit.is_zero() {
            return Err(bad(format!("line {n}: enter either a debit or a credit")));
        }
        if l.debit >= limit
            || l.credit >= limit
            || l.debit.normalize().scale() > 4
            || l.credit.normalize().scale() > 4
        {
            return Err(bad(format!(
                "line {n}: amounts have at most 4 decimal places and must be below 1000000000000"
            )));
        }
        if l.description
            .as_deref()
            .is_some_and(|d| d.chars().count() > 200)
        {
            return Err(bad(format!(
                "line {n}: description is at most 200 characters"
            )));
        }
        debits += l.debit;
        credits += l.credit;
    }
    if debits != credits {
        return Err(bad(format!(
            "debits {debits} and credits {credits} must be equal"
        )));
    }
    for (i, l) in input.lines.iter().enumerate() {
        let a: Option<(Uuid, bool, bool, bool)> = sqlx::query_as(
            "SELECT company_id, postable, active, requires_cost_centre FROM accounts WHERE id = $1",
        )
        .bind(l.account_id)
        .fetch_optional(&mut *c)
        .await?;
        match a {
            None => return Err(bad(format!("line {}: account does not exist", i + 1))),
            Some((co, ..)) if co != input.company_id => {
                return Err(bad(format!(
                    "line {}: account belongs to another company",
                    i + 1
                )))
            }
            Some((_, false, ..)) => {
                return Err(bad(format!(
                    "line {}: a header account takes no postings",
                    i + 1
                )))
            }
            Some((_, _, false, _)) => {
                return Err(bad(format!("line {}: account is inactive", i + 1)))
            }
            Some((.., req)) => {
                if req && l.cost_centre_id.is_none() {
                    return Err(bad(format!(
                        "line {}: this account requires a cost centre",
                        i + 1
                    )));
                }
            }
        }
        if let Some(cc) = l.cost_centre_id {
            let r: Option<(Uuid, bool)> =
                sqlx::query_as("SELECT company_id, active FROM cost_centres WHERE id = $1")
                    .bind(cc)
                    .fetch_optional(&mut *c)
                    .await?;
            match r {
                None => return Err(bad(format!("line {}: cost centre does not exist", i + 1))),
                Some((co, _)) if co != input.company_id => {
                    return Err(bad(format!(
                        "line {}: cost centre belongs to another company",
                        i + 1
                    )))
                }
                Some((_, false)) => {
                    return Err(bad(format!("line {}: cost centre is inactive", i + 1)))
                }
                Some(_) => {}
            }
        }
    }
    // The legal number is taken when the entry is posted (ADR 0056); a draft carries a placeholder.
    let number = crate::fiscal::draft_number(c).await?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO journal_entries (tenant_id, company_id, number, entry_date, currency, memo, reverses_id, created_by, system_generated)
         VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(input.company_id)
    .bind(&number)
    .bind(input.entry_date)
    .bind(currency)
    .bind(memo)
    .bind(reverses)
    .bind(created_by)
    .bind(system_generated)
    .fetch_one(&mut *c)
    .await?;
    for (i, l) in input.lines.iter().enumerate() {
        sqlx::query(
            "INSERT INTO journal_lines (tenant_id, entry_id, line_no, account_id, debit, credit, description, cost_centre_id)
             VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(id)
        .bind(i as i32 + 1)
        .bind(l.account_id)
        .bind(l.debit)
        .bind(l.credit)
        .bind(l.description.as_deref().map(str::trim).filter(|d| !d.is_empty()))
        .bind(l.cost_centre_id)
        .execute(&mut *c)
        .await?;
    }
    let action = if reverses.is_some() {
        "journal_entry.reversal_created"
    } else {
        "journal_entry.created"
    };
    actor
        .record(
            c,
            action,
            "journal_entry",
            id,
            json!({ "number": number, "reverses": reverses }),
        )
        .await?;
    Ok(id)
}

pub async fn create(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    input: EntryInput,
) -> Result<Entry, ApiError> {
    let id = insert_entry(c, actor, &input, None, actor.user_id).await?;
    get(c, id).await
}

pub async fn get(c: &mut PgConnection, id: Uuid) -> Result<Entry, ApiError> {
    let header: EntryHeader = sqlx::query_as(concat!(select!(), " WHERE e.id = $1"))
        .bind(id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or(ApiError::NotFound("journal entry"))?;
    let lines = sqlx::query_as(
        "SELECT l.line_no, l.account_id, a.code AS account_code, a.name AS account_name, l.debit, l.credit, l.description,
                l.cost_centre_id, cc.code AS cost_centre_code
           FROM journal_lines l JOIN accounts a ON a.tenant_id = l.tenant_id AND a.id = l.account_id
           LEFT JOIN cost_centres cc ON cc.tenant_id = l.tenant_id AND cc.id = l.cost_centre_id
          WHERE l.entry_id = $1 ORDER BY l.line_no",
    )
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    Ok(Entry { header, lines })
}

pub async fn list(c: &mut PgConnection, p: &ListParams) -> Result<EntryPage, ApiError> {
    let limit = p.limit.unwrap_or(25);
    let offset = p.offset.unwrap_or(0);
    if !(1..=200).contains(&limit) || offset < 0 {
        return Err(bad("limit must be 1-200 and offset 0 or more"));
    }
    if p.status
        .as_deref()
        .is_some_and(|s| s != "draft" && s != "posted")
    {
        return Err(bad("unknown status"));
    }
    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM journal_entries e WHERE ($1::uuid IS NULL OR e.company_id = $1) AND ($2::text IS NULL OR e.status = $2)",
    )
    .bind(p.company_id)
    .bind(&p.status)
    .fetch_one(&mut *c)
    .await?;
    let items = sqlx::query_as(concat!(
        select!(),
        " WHERE ($1::uuid IS NULL OR e.company_id = $1) AND ($2::text IS NULL OR e.status = $2)
          ORDER BY e.created_at DESC, e.number DESC LIMIT $3 OFFSET $4"
    ))
    .bind(p.company_id)
    .bind(&p.status)
    .bind(limit)
    .bind(offset)
    .fetch_all(&mut *c)
    .await?;
    Ok(EntryPage {
        items,
        total,
        limit,
        offset,
    })
}

/// Posts a draft into the open fiscal period that covers its date. 409 when the poster created it, when no period
/// covers the date, or when that period is closed.
pub async fn post(c: &mut PgConnection, actor: &Actor<'_>, id: Uuid) -> Result<Entry, ApiError> {
    let e: Option<(String, Uuid, Uuid, NaiveDate, String, bool)> = sqlx::query_as(
        "SELECT status, created_by, company_id, entry_date, number, system_generated FROM journal_entries WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *c)
    .await?;
    let (status, created_by, company, date, number, system) =
        e.ok_or(ApiError::NotFound("journal entry"))?;
    if status != "draft" {
        return Err(ApiError::Conflict("the entry is already posted".into()));
    }
    if created_by == actor.user_id && !system {
        return Err(ApiError::Conflict(
            "the person who created an entry cannot post it".into(),
        ));
    }
    // FOR SHARE blocks a concurrent close until this transaction ends.
    let period: Option<(Uuid, String, String)> = sqlx::query_as(
        "SELECT id, status, name FROM fiscal_periods WHERE company_id = $1 AND $2 BETWEEN start_date AND end_date FOR SHARE",
    )
    .bind(company)
    .bind(date)
    .fetch_optional(&mut *c)
    .await?;
    let period_id = match period {
        None => {
            return Err(ApiError::Conflict(format!(
                "no fiscal period covers {date}"
            )))
        }
        Some((_, s, name)) if s != "open" => {
            return Err(ApiError::Conflict(format!(
                "fiscal period {name} is closed"
            )))
        }
        Some((p, ..)) => p,
    };
    // Number at issue, under the sequence row's lock, in the UPDATE that posts the entry (so the chain hash covers it).
    let (year, _) = crate::fiscal::open_year(c, company, date).await?;
    let number = if number.starts_with(crate::fiscal::PLACEHOLDER) {
        crate::fiscal::allocate(c, company, "journal_entry", "JE", year).await?
    } else {
        number
    };
    sqlx::query("UPDATE journal_entries SET status = 'posted', number = $4, period_id = $2, posted_by = $3, posted_at = now() WHERE id = $1")
        .bind(id)
        .bind(period_id)
        .bind(actor.user_id)
        .bind(&number)
        .execute(&mut *c)
        .await?;
    actor
        .record(
            c,
            "journal_entry.posted",
            "journal_entry",
            id,
            json!({ "number": number, "period_id": period_id }),
        )
        .await?;
    get(c, id).await
}

/// Writes a draft that mirrors a posted entry with debits and credits swapped and a link to the original. It is
/// posted like any other entry, by someone other than its creator, into the period covering its date.
pub async fn reverse(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    id: Uuid,
    input: ReverseInput,
) -> Result<Entry, ApiError> {
    reverse_as(c, actor, actor.user_id, id, input).await
}

/// Like [`reverse`] but records `creator` as the entry's creator, so a subledger can write a reversal on behalf of
/// the person who posted the original and let a different person post it.
pub(crate) async fn reverse_as(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    creator: Uuid,
    id: Uuid,
    input: ReverseInput,
) -> Result<Entry, ApiError> {
    let original = get(c, id).await?;
    let h = &original.header;
    let system: bool =
        sqlx::query_scalar("SELECT system_generated FROM journal_entries WHERE id = $1")
            .bind(id)
            .fetch_one(&mut *c)
            .await?;
    if system {
        return Err(ApiError::Conflict(
            "this entry was generated from a stock document; reverse that document instead".into(),
        ));
    }
    if h.status != "posted" {
        return Err(ApiError::Conflict(
            "only a posted entry can be reversed".into(),
        ));
    }
    if h.reverses_id.is_some() {
        return Err(ApiError::Conflict(
            "a reversing entry cannot itself be reversed".into(),
        ));
    }
    if h.reversed_by_id.is_some() {
        return Err(ApiError::Conflict(
            "the entry has already been reversed".into(),
        ));
    }
    let reversal = EntryInput {
        company_id: h.company_id,
        entry_date: input.entry_date.unwrap_or_else(|| Utc::now().date_naive()),
        currency: h.currency.clone(),
        memo: Some(format!("Reversal of {}", h.number)),
        lines: original
            .lines
            .iter()
            .map(|l| LineInput {
                account_id: l.account_id,
                debit: l.credit,
                credit: l.debit,
                description: l.description.clone(),
                cost_centre_id: l.cost_centre_id,
            })
            .collect(),
    };
    let new_id = insert_entry(c, actor, &reversal, Some(id), creator).await?;
    get(c, new_id).await
}
