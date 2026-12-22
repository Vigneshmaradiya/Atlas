//! Posting a foreign-currency document in the company base currency (ADR 0030): the frozen document rate turns each journal line
//! into base units, each rounded once to the base currency's minor units; one designated line takes the rounding remainder so the
//! entry balances exactly. Settling such an invoice books the realised exchange difference (ADR 0033); revaluation is in `reval`.
use crate::bad;
use crate::journal::LineInput;
use atlas_errors::ApiError;
use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Serialize;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

/// Which ledger a payment or receipt settles; decides the table and the direction of a gain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// A supplier payment settling payables: paying fewer base units than booked is a gain.
    Payment,
    /// A customer receipt settling receivables: receiving more base units than booked is a gain.
    Receipt,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SettlementLine {
    pub invoice_id: Uuid,
    pub invoice_number: String,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub amount: Decimal,
    /// The invoice's frozen rate to the base currency.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub booked_rate: Decimal,
    /// `amount * booked_rate` in base units: what the ledger carries for this part of the invoice.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub booked_base: Decimal,
    /// `amount * settlement rate` in base units: what the bank moves.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub settled_base: Decimal,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Settlement {
    pub currency: String,
    pub base_currency: String,
    /// The rate on the payment date (1 for a base-currency settlement).
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub settlement_rate: Decimal,
    pub rate_date: NaiveDate,
    pub lines: Vec<SettlementLine>,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub booked_total: Decimal,
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub settled_total: Decimal,
    /// Positive: exchange gain; negative: exchange loss; in base units.
    #[serde(with = "rust_decimal::serde::str")]
    #[schema(value_type = String)]
    pub difference: Decimal,
}

/// One part of an invoice in base units: `(booked, settled)`. `before` is what earlier posted settlements already took. The booked
/// value is the difference of the *cumulative* rounded values, `round((before + amount) x rate) - round(before x rate)`, so the
/// parts of an invoice add up to exactly `round(total x rate)` (what the invoice posted) and the control account clears to zero.
/// The settled value is what the bank moves: `round(amount x settlement rate)`.
pub fn value(
    before: Decimal,
    amount: Decimal,
    booked_rate: Decimal,
    settlement_rate: Decimal,
    dp: u32,
) -> (Decimal, Decimal) {
    (
        atlas_currency::to_base(before + amount, booked_rate, dp)
            - atlas_currency::to_base(before, booked_rate, dp),
        atlas_currency::to_base(amount, settlement_rate, dp),
    )
}

/// Values each allocation twice, at the invoice's frozen rate and at the rate of `date`, each rounded once to the base currency's
/// minor units (half away from zero, see [`value`]). The totals are sums of the rounded parts, so the journal entry balances exactly.
/// A base-currency settlement is carried unchanged (rate 1, no difference).
pub async fn settlement(
    c: &mut PgConnection,
    side: Side,
    company: Uuid,
    date: NaiveDate,
    allocs: &[(Uuid, Decimal)],
) -> Result<Settlement, ApiError> {
    let base = atlas_currency::base_currency(c, company).await?;
    let sql = match side {
        Side::Payment => "SELECT i.company_id, i.number, i.currency, i.exchange_rate,
                COALESCE((SELECT sum(a.amount) FROM payment_allocations a JOIN supplier_payments p ON p.tenant_id = a.tenant_id AND p.id = a.payment_id
                           WHERE a.tenant_id = i.tenant_id AND a.invoice_id = i.id AND p.status = 'posted'), 0)
           FROM supplier_invoices i WHERE i.id = $1",
        Side::Receipt => "SELECT i.company_id, i.number, i.currency, i.exchange_rate,
                COALESCE((SELECT sum(a.amount) FROM receipt_allocations a JOIN customer_receipts r ON r.tenant_id = a.tenant_id AND r.id = a.receipt_id
                           WHERE a.tenant_id = i.tenant_id AND a.invoice_id = i.id AND r.status = 'posted'), 0)
           FROM customer_invoices i WHERE i.id = $1",
    };
    let mut rows = Vec::new();
    let mut currency: Option<String> = None;
    for (id, amount) in allocs {
        let r: (Uuid, String, String, Decimal, Decimal) = sqlx::query_as(sql)
            .bind(id)
            .fetch_optional(&mut *c)
            .await?
            .ok_or_else(|| bad("an invoice does not exist"))?;
        if r.0 != company {
            return Err(bad("an invoice belongs to another company"));
        }
        if currency.get_or_insert_with(|| r.2.clone()) != &r.2 {
            return Err(bad("a settlement covers one currency"));
        }
        // A foreign invoice still at rate 1 was never given a rate (ADR 0030): settling it would book a bogus difference.
        atlas_currency::check_postable_rate(&r.2, &base, r.3)?;
        rows.push((*id, r.1, *amount, r.3, r.4));
    }
    let currency = currency.unwrap_or_else(|| base.clone());
    let foreign = currency != base;
    let (rate, rate_date, dp) = if foreign {
        let q = atlas_currency::lookup(c, &currency, &base, date, &[base.as_str()]).await?;
        let rate = q
            .rate
            .round_dp_with_strategy(10, rust_decimal::RoundingStrategy::MidpointAwayFromZero);
        (
            rate,
            q.rate_date,
            atlas_currency::minor_units(c, &base).await?,
        )
    } else {
        (Decimal::ONE, date, 2)
    };
    let lines: Vec<SettlementLine> = rows
        .into_iter()
        .map(
            |(invoice_id, invoice_number, amount, booked_rate, before)| {
                let (booked_base, settled_base) = if foreign {
                    value(before, amount, booked_rate, rate, dp)
                } else {
                    (amount, amount)
                };
                SettlementLine {
                    invoice_id,
                    invoice_number,
                    amount,
                    booked_rate,
                    booked_base,
                    settled_base,
                }
            },
        )
        .collect();
    let booked_total: Decimal = lines.iter().map(|l| l.booked_base).sum();
    let settled_total: Decimal = lines.iter().map(|l| l.settled_base).sum();
    let difference = gain(side, booked_total, settled_total);
    Ok(Settlement {
        currency,
        base_currency: base,
        settlement_rate: rate,
        rate_date,
        lines,
        booked_total,
        settled_total,
        difference,
    })
}

/// Positive = exchange gain: paying fewer base units than booked, or receiving more.
pub fn gain(side: Side, booked: Decimal, settled: Decimal) -> Decimal {
    match side {
        Side::Payment => booked - settled,
        Side::Receipt => settled - booked,
    }
}

/// The extra journal line that books the difference, or `None` when there is none. Debits (booked side plus any loss) equal
/// credits (settled side plus any gain) by construction. 409 naming the missing account when a foreign settlement has no
/// gain or loss account set.
pub async fn difference_line(
    c: &mut PgConnection,
    company: Uuid,
    s: &Settlement,
) -> Result<Option<LineInput>, ApiError> {
    if s.currency == s.base_currency {
        return Ok(None);
    }
    let m = crate::ap::get_account_settings(c, company).await?;
    let (Some(gain), Some(loss)) = (m.fx_gain_account_id, m.fx_loss_account_id) else {
        return Err(ApiError::Conflict(
            "set the exchange gain and exchange loss accounts in the finance account settings before settling a foreign-currency invoice".into(),
        ));
    };
    let d = s.difference;
    Ok(match d.cmp(&Decimal::ZERO) {
        std::cmp::Ordering::Equal => None,
        std::cmp::Ordering::Greater => Some(LineInput {
            account_id: gain,
            debit: Decimal::ZERO,
            credit: d,
            description: Some("exchange gain".into()),
            cost_centre_id: None,
        }),
        std::cmp::Ordering::Less => Some(LineInput {
            account_id: loss,
            debit: -d,
            credit: Decimal::ZERO,
            description: Some("exchange loss".into()),
            cost_centre_id: None,
        }),
    })
}

/// The rate a new invoice takes: its explicit value, else the rate of the order it bills (so one rate runs through the chain).
/// `1` when the order currency is the company's base currency.
pub(crate) async fn invoice_rate(
    c: &mut PgConnection,
    company: Uuid,
    currency: &str,
    order_rate: Decimal,
    explicit: Option<Decimal>,
) -> Result<Decimal, ApiError> {
    let base = atlas_currency::base_currency(c, company).await?;
    // For the base currency only an explicit 1 is accepted (document_rate refuses anything else).
    let given = if currency == base {
        explicit
    } else {
        Some(explicit.unwrap_or(order_rate))
    };
    atlas_currency::document_rate(c, company, currency, chrono::Utc::now().date_naive(), given)
        .await
}

/// Converts the lines of an entry written in `currency` into the company base currency. `lines` carry their own rate (a GRNI
/// line takes the order's rate, the rest the invoice's). The line at `plug` is recomputed so debits equal credits; its side flips
/// when the remainder is larger than its own amount, and it vanishes when it ends at zero. When the currency already is the base,
/// the lines come back unchanged apart from dropping empty ones.
pub(crate) async fn to_base_entry(
    c: &mut PgConnection,
    company: Uuid,
    currency: &str,
    lines: Vec<(LineInput, Decimal)>,
    plug: usize,
) -> Result<(String, Vec<LineInput>), ApiError> {
    let base = atlas_currency::base_currency(c, company).await?;
    if currency == base {
        let out = lines
            .into_iter()
            .map(|l| l.0)
            .filter(|l| !(l.debit.is_zero() && l.credit.is_zero()))
            .collect();
        return Ok((base, out));
    }
    let dp = atlas_currency::minor_units(c, &base).await?;
    Ok((base, convert_lines(lines, plug, dp)))
}

/// The pure part of [`to_base_entry`].
pub fn convert_lines(lines: Vec<(LineInput, Decimal)>, plug: usize, dp: u32) -> Vec<LineInput> {
    let mut out: Vec<LineInput> = lines
        .into_iter()
        .map(|(mut l, rate)| {
            l.debit = atlas_currency::to_base(l.debit, rate, dp);
            l.credit = atlas_currency::to_base(l.credit, rate, dp);
            l
        })
        .collect();
    let net = |l: &LineInput| l.debit - l.credit;
    let others: Decimal = out
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != plug)
        .map(|(_, l)| net(l))
        .sum();
    // The plug's net must cancel everything else.
    let want = -others;
    if let Some(p) = out.get_mut(plug) {
        if want.is_sign_negative() {
            p.debit = Decimal::ZERO;
            p.credit = -want;
        } else {
            p.debit = want;
            p.credit = Decimal::ZERO;
        }
    }
    out.retain(|l| !(l.debit.is_zero() && l.credit.is_zero()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn d(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }
    fn line(debit: &str, credit: &str) -> LineInput {
        LineInput {
            account_id: Uuid::nil(),
            debit: d(debit),
            credit: d(credit),
            description: None,
            cost_centre_id: None,
        }
    }

    #[test]
    fn usd_100_booked_at_83_50_and_settled_at_84_20_is_70_00_either_way() {
        let (booked, settled) = value(d("0"), d("100"), d("83.50"), d("84.20"), 2);
        assert_eq!((booked, settled), (d("8350.00"), d("8420.00")));
        // Receiving more than booked is a gain, paying more than booked is a loss.
        assert_eq!(gain(Side::Receipt, booked, settled), d("70.00"));
        assert_eq!(gain(Side::Payment, booked, settled), d("-70.00"));
        // The other way round (booked 84.20, settled 83.50): a payment gains, a receipt loses.
        let (booked, settled) = value(d("0"), d("100"), d("84.20"), d("83.50"), 2);
        assert_eq!(gain(Side::Payment, booked, settled), d("70.00"));
        assert_eq!(gain(Side::Receipt, booked, settled), d("-70.00"));
    }

    #[test]
    fn partial_settlements_clear_the_invoice_exactly() {
        // 50.00 at 83.4567 posted as 4172.84; 20 + 20 + 10 rounded one by one would drift (1669.13 + 1669.13 + 834.57 = 4172.83).
        let r = d("83.4567");
        let mut before = Decimal::ZERO;
        let mut booked = Decimal::ZERO;
        for part in ["20", "20", "10"] {
            booked += value(before, d(part), r, r, 2).0;
            before += d(part);
        }
        assert_eq!(booked, atlas_currency::to_base(d("50"), r, 2));
        assert_eq!(booked, d("4172.84"));
    }

    #[test]
    fn remainder_goes_on_the_plug_line_and_the_entry_balances() {
        // 100.00 total in a currency worth 83.456 base: receivable 8345.60; two tax lines of 3.33 each round on their own.
        let r = d("83.456");
        let out = convert_lines(
            vec![
                (line("100.00", "0"), r),
                (line("0", "93.34"), r),
                (line("0", "3.33"), r),
                (line("0", "3.33"), r),
            ],
            1,
            2,
        );
        let (dr, cr): (Decimal, Decimal) = (
            out.iter().map(|l| l.debit).sum(),
            out.iter().map(|l| l.credit).sum(),
        );
        assert_eq!(dr, cr);
        assert_eq!(out[0].debit, d("8345.60"));
        assert_eq!(out[2].credit, d("277.91")); // 3.33 * 83.456 = 277.90848
    }

    #[test]
    fn a_remainder_larger_than_the_plug_flips_its_side_and_zero_lines_vanish() {
        // Everything but the plug already covers the receivable: the plug (revenue) ends at exactly zero and disappears.
        let out = convert_lines(
            vec![
                (line("10.00", "0"), d("1.5")),
                (line("0", "0"), d("1.5")),
                (line("0", "10.00"), d("1.5")),
            ],
            1,
            2,
        );
        assert_eq!(out.len(), 2);
        // A plug that must go the other way: debit-heavy remainder on a credit-side plug becomes a debit.
        let out = convert_lines(
            vec![
                (line("0", "1.00"), d("1")),
                (line("0", "0"), d("1")),
                (line("5.00", "0"), d("1")),
            ],
            1,
            2,
        );
        assert_eq!(out[1].credit, d("4.00"));
        let out = convert_lines(
            vec![
                (line("0", "5.00"), d("1")),
                (line("0", "0"), d("1")),
                (line("1.00", "0"), d("1")),
            ],
            1,
            2,
        );
        assert_eq!(out[1].debit, d("4.00"));
    }
}
