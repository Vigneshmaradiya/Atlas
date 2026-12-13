//! Posting a foreign-currency document in the company base currency (ADR 0057): the frozen document rate turns each journal line
//! into base units, each rounded once to the base currency's minor units; one designated line takes the rounding remainder so the
//! entry balances exactly. Realised and unrealised exchange differences are NOT built.
use crate::journal::LineInput;
use atlas_errors::ApiError;
use rust_decimal::Decimal;
use sqlx::PgConnection;
use uuid::Uuid;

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
