//! The tax arithmetic, with no database: exclusive and inclusive pricing, additive and compounding groups, rounding per
//! line or per document (half-up). Money is `Decimal`, never a float.
use rust_decimal::{Decimal, RoundingStrategy};
use uuid::Uuid;

const HUNDRED: Decimal = Decimal::from_parts(100, 0, 0, false, 0);

/// Half-up (midpoint away from zero) to 2 places.
pub fn r2(d: Decimal) -> Decimal {
    d.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rounding {
    Line,
    Document,
}

/// One tax in a rule. `code_id` is `None` for an ad-hoc rate.
#[derive(Debug, Clone, PartialEq)]
pub struct Comp {
    pub code_id: Option<Uuid>,
    pub code: Option<String>,
    /// Percent.
    pub rate: Decimal,
}

/// How a line is taxed: the codes in order, whether the price contains the tax, whether each code's base includes the
/// tax of the codes before it.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub inclusive: bool,
    pub compounding: bool,
    pub comps: Vec<Comp>,
}

/// The tax of one code on one line, as stored in the invoice's snapshot rows.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub code_id: Option<Uuid>,
    pub code: Option<String>,
    pub rate: Decimal,
    pub base: Decimal,
    pub amount: Decimal,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LineTax {
    /// Sum of the parts.
    pub tax: Decimal,
    pub parts: Vec<Part>,
}

/// Unrounded tax per component for one line.
fn unrounded(amount: Decimal, rule: &Rule) -> Vec<Decimal> {
    let factor = if rule.compounding {
        rule.comps
            .iter()
            .fold(Decimal::ONE, |f, c| f * (Decimal::ONE + c.rate / HUNDRED))
    } else {
        Decimal::ONE + rule.comps.iter().map(|c| c.rate).sum::<Decimal>() / HUNDRED
    };
    let net = if rule.inclusive {
        amount / factor
    } else {
        amount
    };
    let mut base = net;
    rule.comps
        .iter()
        .map(|c| {
            let t = base * c.rate / HUNDRED;
            if rule.compounding {
                base += t;
            }
            t
        })
        .collect()
}

/// Taxes every line of a document. `amounts` are the lines' totals as entered (gross when the rule is inclusive);
/// a `None` rule means no tax. Per line, each tax is rounded half-up; per document, each code's total is rounded once
/// and the difference to the sum of the line roundings goes to the line with the largest amount of that code.
pub fn compute(amounts: &[Decimal], rules: &[Option<Rule>], mode: Rounding) -> Vec<LineTax> {
    let raw: Vec<Vec<Decimal>> = amounts
        .iter()
        .zip(rules)
        .map(|(a, r)| r.as_ref().map_or(vec![], |r| unrounded(*a, r)))
        .collect();
    let mut rounded: Vec<Vec<Decimal>> = raw
        .iter()
        .map(|v| v.iter().map(|d| r2(*d)).collect())
        .collect();
    if mode == Rounding::Document {
        // The key of a component is its code (or the ad-hoc rate).
        let key = |c: &Comp| (c.code_id, c.rate);
        let mut seen: Vec<(Option<Uuid>, Decimal)> = Vec::new();
        for r in rules.iter().flatten() {
            for c in &r.comps {
                if !seen.contains(&key(c)) {
                    seen.push(key(c));
                }
            }
        }
        for k in seen {
            let at: Vec<(usize, usize)> = rules
                .iter()
                .enumerate()
                .filter_map(|(i, r)| r.as_ref().map(|r| (i, r)))
                .flat_map(|(i, r)| {
                    r.comps
                        .iter()
                        .enumerate()
                        .filter(move |(_, c)| key(c) == k)
                        .map(move |(j, _)| (i, j))
                })
                .collect();
            let total = r2(at.iter().map(|(i, j)| raw[*i][*j]).sum());
            let got: Decimal = at.iter().map(|(i, j)| rounded[*i][*j]).sum();
            if let Some((i, j)) = at.iter().copied().max_by_key(|(i, j)| rounded[*i][*j]) {
                rounded[i][j] += total - got;
            }
        }
    }
    amounts
        .iter()
        .zip(rules)
        .zip(&rounded)
        .map(|((amount, rule), taxes)| {
            let Some(rule) = rule else {
                return LineTax {
                    tax: Decimal::ZERO,
                    parts: vec![],
                };
            };
            let tax: Decimal = taxes.iter().sum();
            let net = if rule.inclusive {
                amount - tax
            } else {
                *amount
            };
            let mut base = net;
            let parts = rule
                .comps
                .iter()
                .zip(taxes)
                .map(|(c, t)| {
                    let p = Part {
                        code_id: c.code_id,
                        code: c.code.clone(),
                        rate: c.rate,
                        base,
                        amount: *t,
                    };
                    if rule.compounding {
                        base += *t;
                    }
                    p
                })
                .collect();
            LineTax { tax, parts }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Decimal {
        s.parse().unwrap()
    }
    fn rule(inclusive: bool, compounding: bool, rates: &[&str]) -> Option<Rule> {
        Some(Rule {
            inclusive,
            compounding,
            comps: rates
                .iter()
                .map(|r| Comp {
                    code_id: Some(Uuid::from_u128(
                        r.len() as u128 + d(r).to_string().len() as u128,
                    )),
                    code: None,
                    rate: d(r),
                })
                .collect(),
        })
    }

    #[test]
    fn exclusive_and_inclusive() {
        let ex = compute(
            &[d("100.00")],
            &[rule(false, false, &["20"])],
            Rounding::Line,
        );
        assert_eq!(ex[0].tax, d("20.00"));
        assert_eq!(ex[0].parts[0].base, d("100.00"));
        // 120 gross at 20%: net 100, tax 20.
        let inc = compute(
            &[d("120.00")],
            &[rule(true, false, &["20"])],
            Rounding::Line,
        );
        assert_eq!(
            (inc[0].tax, inc[0].parts[0].base),
            (d("20.00"), d("100.00"))
        );
        // 10.00 gross at 5%: tax is 10 - 10/1.05 = 0.476..., rounded 0.48; net 9.52.
        let odd = compute(&[d("10.00")], &[rule(true, false, &["5"])], Rounding::Line);
        assert_eq!((odd[0].tax, odd[0].parts[0].base), (d("0.48"), d("9.52")));
    }

    #[test]
    fn half_up_not_bankers() {
        // 2.50 at 10% = 0.25 exactly; 0.05 at 10% = 0.005 -> 0.01 (half-up).
        let t = compute(&[d("0.05")], &[rule(false, false, &["10"])], Rounding::Line);
        assert_eq!(t[0].tax, d("0.01"));
    }

    #[test]
    fn line_versus_document_rounding() {
        // Three lines of 0.33 at 10%: 0.033 each -> 0.03 per line (0.09), but 0.99 x 10% = 0.099 -> 0.10 per document.
        let amounts = [d("0.33"), d("0.33"), d("0.33")];
        let rules = [
            rule(false, false, &["10"]),
            rule(false, false, &["10"]),
            rule(false, false, &["10"]),
        ];
        let line: Decimal = compute(&amounts, &rules, Rounding::Line)
            .iter()
            .map(|l| l.tax)
            .sum();
        let doc = compute(&amounts, &rules, Rounding::Document);
        assert_eq!(line, d("0.09"));
        assert_eq!(doc.iter().map(|l| l.tax).sum::<Decimal>(), d("0.10"));
        // The residual lands on one line only.
        assert_eq!(doc.iter().filter(|l| l.tax != d("0.03")).count(), 1);
    }

    #[test]
    fn additive_and_compounding_groups() {
        // 10% and 5% on 100: additive 10 + 5; compounding 10 + 5.50.
        let add = compute(
            &[d("100")],
            &[rule(false, false, &["10", "5"])],
            Rounding::Line,
        );
        assert_eq!(
            add[0].parts.iter().map(|p| p.amount).collect::<Vec<_>>(),
            vec![d("10.00"), d("5.00")]
        );
        let comp = compute(
            &[d("100")],
            &[rule(false, true, &["10", "5"])],
            Rounding::Line,
        );
        assert_eq!(comp[0].parts[1].base, d("110.00"));
        assert_eq!(comp[0].tax, d("15.50"));
        // Inclusive compounding: 115.50 gross -> net 100.
        let inc = compute(
            &[d("115.50")],
            &[rule(true, true, &["10", "5"])],
            Rounding::Line,
        );
        assert_eq!(
            (inc[0].tax, inc[0].parts[0].base),
            (d("15.50"), d("100.00"))
        );
    }

    #[test]
    fn no_rule_means_no_tax() {
        let t = compute(&[d("50")], &[None], Rounding::Document);
        assert_eq!((t[0].tax, t[0].parts.len()), (Decimal::ZERO, 0));
    }
}
