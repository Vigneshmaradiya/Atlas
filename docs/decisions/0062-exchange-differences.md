# 0062: Realised exchange differences and month-end revaluation

Status: accepted for the settlement slice (PR 1) by the product owner's instruction. **No accounting-correctness claim.** No accountant
or auditor has reviewed it. Builds on ADR 0057 (multi-currency), which refused to settle a foreign-currency invoice.
Month-end revaluation is the second half of this ADR.

## Decision: realised difference at settlement

1. **Accounts.** `finance_account_settings` gets `fx_gain_account_id` (an **income** account) and `fx_loss_account_id` (an
   **expense** account that does not require a cost centre), migration 0061: composite FKs to `accounts`, column `UPDATE` grant like
   the existing columns. Both are set on Finance settings. Without both, **posting** a payment or receipt of a foreign-currency
   invoice is refused (409) naming the missing setting, even when the difference would be zero (a rule that depends on the day's
   rate is harder to explain). Base-currency settlements are untouched and need neither account.
2. **The 409 on foreign-currency allocations in payments and receipts is removed.** One payment or receipt still covers one currency.
3. **Valuation.** For every allocation of `amount` (in the invoice currency):
   - *booked base* = `round(amount x invoice's frozen exchange_rate)`;
   - *settled base* = `round(amount x settlement rate)`, where the settlement rate is the ADR 0057 lookup from the invoice currency to
     the base currency on the **payment or receipt date** (direct, inverse or triangulated; the newest row of the newest date on or
     before it; a missing rate is a 422), rounded to 10 places as for documents.
   - Rounding: each value is rounded **once** to the base currency's minor units, **half away from zero** (ADR 0057 rule 5). Totals
     are the **sums of the rounded parts**, so nothing is rounded twice and the entry balances by construction.
4. **Entry** (in the base currency, one entry, same transaction as the posting, audited by the existing posted event, which now also
   carries the rate, booked and settled totals and the difference):
   - payment: Dr payable = booked total, Cr bank = settled total; paying fewer base units than booked is a **gain** (Cr gain
     account), more is a **loss** (Dr loss account);
   - receipt: Dr bank = settled total, Cr receivable = booked total; receiving more is a gain, less a loss.
   Debits equal credits exactly: booked + loss = settled + gain on the payable side, mirrored on the receivable side.
5. **Partial settlements** clear the invoice exactly. The booked part is the difference of cumulative rounded values,
   `round((paid_before + amount) x rate) - round(paid_before x rate)`, where `paid_before` counts posted settlements only. All parts
   of one invoice therefore add up to `round(total x rate)`, which is what the invoice posted, and the payable or receivable
   account returns to zero however an invoice is split. (The settled side is what the bank moved, rounded per part.)
   A foreign invoice still at rate 1 (never given a rate, ADR 0057) cannot be settled: it is refused like posting it.
6. **Preview.** `GET /fx/settlement-preview?kind=payment|receipt&company_id&date&allocations=id:amount,...`
   returns the same numbers the posting will use (it calls the same function) and whether the two accounts are set. It writes
   nothing. Needs `finance.read` for a payment and `customer_invoice.read` for a receipt (the forms' own permissions). The payment and receipt forms show it ("Booked at 83.5, paid at 84.2: exchange loss 70.00"). Posting looks the rate up
   again, so **the preview can differ from the posted result if a rate is added between the two**; the posted entry is the truth.
7. **Rate not stored on the payment.** The settlement rate is looked up at posting and recorded in the audit entry (`settlement_rate`, with the booked and settled totals); a payment draft
   has no rate field. If a rate must be fixed by hand, add a rate row for that date first.

Worked example (base INR): invoice 100.00 USD booked at 83.50 = 8,350.00. Paid on a day when 1 USD = 84.20: 8,420.00. Payment: Dr
payable 8,350.00, Dr exchange loss 70.00, Cr bank 8,420.00. The same amounts on a receipt: Dr bank 8,420.00, Cr receivable 8,350.00,
Cr exchange gain 70.00.

## Decision: month-end revaluation (unrealised difference)

1. **Preview** `GET /fx/revaluation-preview?company_id&as_of` (`finance.read`; writes nothing). Lists posted customer and supplier invoices
   in a currency other than the base, dated on or before the day, with an open balance counting only settlements dated on or before
   it. Per invoice: open amount, booked rate, **booked value** of the open part (`round(total x rate) - round(settled x rate)`, the
   value the ledger still carries), the current rate (the ADR 0057 lookup at the day; none is a 422), **new value**
   `round(open x current rate)` (same rounding rule), and the difference. A receivable worth more is a gain, a payable worth more
   is a loss. Totals are sums of the rounded parts.
2. **Posting** `POST /fx/revaluation {company_id, as_of}` (`journal.post`) writes in one transaction, in the base currency:
   one entry dated `as_of` (each control account, receivable and payable, adjusted by the net change of its invoices; the gain
   account credited with the sum of the gains and the loss account debited with the sum of the losses; it balances because each
   invoice does), and its **reversal dated the next day** (every line swapped, linked by `reverses_id`, so the pair nets to zero
   on every account). Both are system-generated entries, posted by the person who asked (no second person, as with stock
   postings); both land in the open period covering their date, so the next period must exist and be open (a 409 says which date
   has none, and nothing is written). One audit entry records the day, both entry ids and the net difference.
3. **Once per day.** `fx_revaluations` (migration 0062, unique per company and day) refuses a second revaluation of the same
   day (409). Also refused: nothing differs, or the receivable, payable, gain or loss account is not set.
4. **Reversal mechanism.** The reversal is written with the same link as a manual reversal (`reverses_id`) but by the revaluation
   itself, because the ordinary reverse refuses system entries and a manual draft needs a second person.
5. **Between revaluation and reversal.** A settlement dated in between still compares the invoice's frozen rate with the rate of
   its date (rule 3 above), not with the revalued figure; the reversal removes the revaluation entirely the next day, so no
   unrealised amount is left behind. An unrealised difference is therefore carried only on the as-of day.
6. **Screen** Finance > Revaluation: company and day, the preview list and totals, and a black Post revaluation button that
   is disabled when posting would be refused.

## Not built

- Revaluation of foreign-currency bank balances and of the stock or fixed assets; only open invoices are revalued.

- Foreign-currency bank accounts and rate overrides on a payment; the bank account is a base-currency account.
- Settling an invoice from a different currency than its own (one payment covers one currency).
- Any expert review. Do not use this for statutory accounts.
