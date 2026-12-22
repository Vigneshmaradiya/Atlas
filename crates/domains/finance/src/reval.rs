//! Month-end revaluation of open foreign-currency receivables and payables (ADR 0033). The preview writes nothing; posting writes
//! one entry dated the as-of day and its reversal dated the next day, both in the base currency and in one transaction.
use crate::bad;
use crate::journal::{self, EntryInput, LineInput};
use atlas_audit::Actor;
use atlas_errors::ApiError;
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Serialize;
use serde_json::json;
use sqlx::PgConnection;
use std::collections::BTreeMap;
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Serialize, ToSchema)]
pub struct RevalLine {
    /// `receivable` or `payable`.
    pub kind: String,
    pub invoice_id: Uuid,
    pub number: String,
    pub party: String,
    pub currency: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub open: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub booked_rate: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub booked_base: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub current_rate: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub new_base: Decimal,
    /// Positive: unrealised gain; negative: unrealised loss (base units).
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub difference: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RevalPreview {
    pub company_id: Uuid,
    pub as_of: NaiveDate,
    pub base_currency: String,
    pub lines: Vec<RevalLine>,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub booked_total: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub new_total: Decimal,
    /// Net of all differences: positive gain, negative loss.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub difference_total: Decimal,
    /// False when the receivable, payable, gain or loss account is not set (posting would be refused).
    pub accounts_configured: bool,
    /// The entry of an earlier revaluation of this day, if any (posting would be refused).
    pub already_posted: Option<Uuid>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Revaluation {
    pub entry_id: Uuid,
    pub reversal_entry_id: Uuid,
    pub as_of: NaiveDate,
    pub reversal_date: NaiveDate,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub difference_total: Decimal,
}

/// Open foreign-currency invoices as of `as_of`, each valued at its frozen rate and at the rate of that day. Booked value of the
/// open part is `round(total x rate) - round(settled x rate)`, the same cumulative rule as settlement, so it is what the ledger
/// still carries for the invoice. New value is `round(open x current rate)`. Posted invoices dated on or before the day, with
/// settlements dated on or before it, only. A currency without a rate on or before the day is a 422.
pub async fn preview(
    c: &mut PgConnection,
    company: Uuid,
    as_of: NaiveDate,
) -> Result<RevalPreview, ApiError> {
    let base = atlas_currency::base_currency(c, company).await?;
    let dp = atlas_currency::minor_units(c, &base).await?;
    let mut lines = Vec::new();
    let mut rates: BTreeMap<String, Decimal> = BTreeMap::new();
    for kind in ["receivable", "payable"] {
        let sql = if kind == "receivable" {
            "SELECT i.id, i.number, p.name, i.currency, i.total, i.exchange_rate,
                    COALESCE((SELECT sum(a.amount) FROM receipt_allocations a JOIN customer_receipts r ON r.tenant_id = a.tenant_id AND r.id = a.receipt_id
                               WHERE a.tenant_id = i.tenant_id AND a.invoice_id = i.id AND r.status = 'posted' AND r.receipt_date <= $2), 0)
               FROM customer_invoices i JOIN customers p ON p.tenant_id = i.tenant_id AND p.id = i.customer_id
              WHERE i.company_id = $1 AND i.status = 'posted' AND i.invoice_date <= $2 AND i.currency <> $3 ORDER BY i.number"
        } else {
            "SELECT i.id, i.number, p.name, i.currency, i.total, i.exchange_rate,
                    COALESCE((SELECT sum(a.amount) FROM payment_allocations a JOIN supplier_payments r ON r.tenant_id = a.tenant_id AND r.id = a.payment_id
                               WHERE a.tenant_id = i.tenant_id AND a.invoice_id = i.id AND r.status = 'posted' AND r.payment_date <= $2), 0)
               FROM supplier_invoices i JOIN suppliers p ON p.tenant_id = i.tenant_id AND p.id = i.supplier_id
              WHERE i.company_id = $1 AND i.status = 'posted' AND i.invoice_date <= $2 AND i.currency <> $3 ORDER BY i.number"
        };
        let rows: Vec<(Uuid, String, String, String, Decimal, Decimal, Decimal)> =
            sqlx::query_as(sql)
                .bind(company)
                .bind(as_of)
                .bind(&base)
                .fetch_all(&mut *c)
                .await?;
        for (invoice_id, number, party, currency, total, booked_rate, paid) in rows {
            let open = total - paid;
            if open <= Decimal::ZERO {
                continue;
            }
            let current_rate = match rates.get(&currency) {
                Some(r) => *r,
                None => {
                    let q = atlas_currency::lookup(c, &currency, &base, as_of, &[base.as_str()])
                        .await?;
                    let r = q.rate.round_dp_with_strategy(
                        10,
                        rust_decimal::RoundingStrategy::MidpointAwayFromZero,
                    );
                    rates.insert(currency.clone(), r);
                    r
                }
            };
            let booked_base = atlas_currency::to_base(total, booked_rate, dp)
                - atlas_currency::to_base(paid, booked_rate, dp);
            let new_base = atlas_currency::to_base(open, current_rate, dp);
            lines.push(RevalLine {
                kind: kind.into(),
                invoice_id,
                number,
                party,
                currency,
                open,
                booked_rate,
                booked_base,
                current_rate,
                new_base,
                difference: gain(kind == "receivable", booked_base, new_base),
            });
        }
    }
    let m = crate::ap::get_account_settings(c, company).await?;
    let needs = |k: &str| lines.iter().any(|l| l.kind == k);
    let accounts_configured = m.fx_gain_account_id.is_some()
        && m.fx_loss_account_id.is_some()
        && (!needs("receivable") || m.receivable_account_id.is_some())
        && (!needs("payable") || m.payable_account_id.is_some());
    let already_posted: Option<Uuid> = sqlx::query_scalar(
        "SELECT entry_id FROM fx_revaluations WHERE company_id = $1 AND as_of = $2",
    )
    .bind(company)
    .bind(as_of)
    .fetch_optional(&mut *c)
    .await?;
    Ok(RevalPreview {
        company_id: company,
        as_of,
        base_currency: base,
        booked_total: lines.iter().map(|l| l.booked_base).sum(),
        new_total: lines.iter().map(|l| l.new_base).sum(),
        difference_total: lines.iter().map(|l| l.difference).sum(),
        lines,
        accounts_configured,
        already_posted,
    })
}

/// A receivable worth more than booked is a gain; a payable worth more is a loss.
pub fn gain(receivable: bool, booked: Decimal, new: Decimal) -> Decimal {
    if receivable {
        new - booked
    } else {
        booked - new
    }
}

/// The adjusting entry: each invoice's change on its control account, netted per account, against the gain account (credit, sum of
/// the gains) and the loss account (debit, sum of the losses). Balanced by construction: each invoice balances on its own.
pub fn entry_lines(
    lines: &[RevalLine],
    receivable: Option<Uuid>,
    payable: Option<Uuid>,
    gain_acct: Uuid,
    loss_acct: Uuid,
) -> Vec<LineInput> {
    let (mut r, mut p, mut g, mut l) = (Decimal::ZERO, Decimal::ZERO, Decimal::ZERO, Decimal::ZERO);
    for x in lines {
        let d = x.new_base - x.booked_base; // change of the control account's carrying amount
        if x.kind == "receivable" {
            r += d
        } else {
            p += d
        }
        if x.difference.is_sign_positive() {
            g += x.difference
        } else {
            l -= x.difference
        }
    }
    let mut out = Vec::new();
    let mut push = |account_id: Uuid, debit: Decimal, credit: Decimal, what: &str| {
        if !(debit.is_zero() && credit.is_zero()) {
            out.push(LineInput {
                account_id,
                debit,
                credit,
                description: Some(what.into()),
                cost_centre_id: None,
            });
        }
    };
    if let Some(a) = receivable {
        push(
            a,
            r.max(Decimal::ZERO),
            (-r).max(Decimal::ZERO),
            "revaluation of receivables",
        );
    }
    if let Some(a) = payable {
        // A payable is a credit balance: a larger amount owed is a credit.
        push(
            a,
            (-p).max(Decimal::ZERO),
            p.max(Decimal::ZERO),
            "revaluation of payables",
        );
    }
    push(gain_acct, Decimal::ZERO, g, "unrealised exchange gain");
    push(loss_acct, l, Decimal::ZERO, "unrealised exchange loss");
    out
}

/// Posts the revaluation of `as_of` and its reversal dated the next day, in one transaction. The entries are generated by the
/// system and posted by the person who asked (like stock postings), so no second person is needed. 409 when the day was already
/// revalued, nothing differs, an account is missing, or no open fiscal period covers either date.
pub async fn post(
    c: &mut PgConnection,
    actor: &Actor<'_>,
    company: Uuid,
    as_of: NaiveDate,
) -> Result<Revaluation, ApiError> {
    let ok: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM companies WHERE id = $1)")
        .bind(company)
        .fetch_one(&mut *c)
        .await?;
    if !ok {
        return Err(bad("company does not exist"));
    }
    // Two people pressing the button at once queue here; the second then finds the row.
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('fx_revaluation:' || $1::text, 62))",
    )
    .bind(company)
    .execute(&mut *c)
    .await?;
    let pv = preview(c, company, as_of).await?;
    if pv.already_posted.is_some() {
        return Err(ApiError::Conflict(format!("{as_of} was already revalued")));
    }
    let m = crate::ap::get_account_settings(c, company).await?;
    if !pv.accounts_configured {
        return Err(ApiError::Conflict(
            "set the receivable, payable, exchange gain and exchange loss accounts in the finance account settings before revaluing".into(),
        ));
    }
    let lines = entry_lines(
        &pv.lines,
        m.receivable_account_id,
        m.payable_account_id,
        m.fx_gain_account_id.expect("checked"),
        m.fx_loss_account_id.expect("checked"),
    );
    if lines.len() < 2 {
        return Err(ApiError::Conflict(
            "nothing to revalue: no open foreign-currency invoice differs from its booked value"
                .into(),
        ));
    }
    let next = as_of
        .succ_opt()
        .ok_or_else(|| bad("the date is out of range"))?;
    let entry = EntryInput {
        company_id: company,
        entry_date: as_of,
        currency: pv.base_currency.clone(),
        memo: Some(format!("Month-end revaluation as of {as_of}")),
        lines,
    };
    let id = journal::insert_entry_with(c, actor, &entry, None, actor.user_id, true).await?;
    journal::post(c, actor, id).await?;
    let reversal = EntryInput {
        company_id: company,
        entry_date: next,
        currency: pv.base_currency.clone(),
        memo: Some(format!("Reversal of revaluation as of {as_of}")),
        lines: entry
            .lines
            .iter()
            .map(|l| LineInput {
                account_id: l.account_id,
                debit: l.credit,
                credit: l.debit,
                description: l.description.clone(),
                cost_centre_id: None,
            })
            .collect(),
    };
    let rid =
        journal::insert_entry_with(c, actor, &reversal, Some(id), actor.user_id, true).await?;
    journal::post(c, actor, rid).await?;
    sqlx::query("INSERT INTO fx_revaluations (tenant_id, company_id, as_of, entry_id, reversal_entry_id, created_by) VALUES (NULLIF(current_setting('app.tenant_id', true), '')::uuid, $1, $2, $3, $4, $5)")
        .bind(company).bind(as_of).bind(id).bind(rid).bind(actor.user_id).execute(&mut *c).await?;
    actor
        .record(
            c,
            "fx_revaluation.posted",
            "company",
            company,
            json!({
        "as_of": as_of, "entry_id": id, "reversal_entry_id": rid, "reversal_date": next,
        "difference_total": pv.difference_total.to_string(), "invoices": pv.lines.len() }),
        )
        .await?;
    Ok(Revaluation {
        entry_id: id,
        reversal_entry_id: rid,
        as_of,
        reversal_date: next,
        difference_total: pv.difference_total,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;
    fn d(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }
    fn line(kind: &str, booked: &str, new: &str) -> RevalLine {
        let (b, n) = (d(booked), d(new));
        RevalLine {
            kind: kind.into(),
            invoice_id: Uuid::nil(),
            number: "x".into(),
            party: "p".into(),
            currency: "USD".into(),
            open: d("1"),
            booked_rate: d("1"),
            booked_base: b,
            current_rate: d("1"),
            new_base: n,
            difference: gain(kind == "receivable", b, n),
        }
    }

    #[test]
    fn receivable_up_and_payable_up_balance_with_gain_and_loss() {
        // 100 USD receivable 8350 -> 8420 (gain 70); 50 USD payable 4175 -> 4210 (loss 35).
        let (r, p, g, l) = (
            Uuid::from_u128(1),
            Uuid::from_u128(2),
            Uuid::from_u128(3),
            Uuid::from_u128(4),
        );
        let out = entry_lines(
            &[
                line("receivable", "8350", "8420"),
                line("payable", "4175", "4210"),
            ],
            Some(r),
            Some(p),
            g,
            l,
        );
        let of = |a: Uuid| {
            out.iter()
                .find(|x| x.account_id == a)
                .map(|x| (x.debit, x.credit))
        };
        assert_eq!(of(r), Some((d("70"), d("0"))));
        assert_eq!(of(p), Some((d("0"), d("35"))));
        assert_eq!(of(g), Some((d("0"), d("70"))));
        assert_eq!(of(l), Some((d("35"), d("0"))));
        let (dr, cr): (Decimal, Decimal) = (
            out.iter().map(|x| x.debit).sum(),
            out.iter().map(|x| x.credit).sum(),
        );
        assert_eq!(dr, cr);
    }
}
