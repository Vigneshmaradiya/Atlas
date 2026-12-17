# 0057: Multi-currency foundation (catalogue, daily rates, conversion, base-currency posting)

Status: accepted for the foundation slice (product plan Q1), by the product owner's instruction. **No accounting-correctness claim.**
No accountant or auditor has reviewed it. Realised and unrealised exchange gain or loss are **not built** (see "Not built").
Source: `docs/strategy/gap-analysis.md` (Q1), ADR 0024 (finance), 0043 (tax rounding), 0055 (ledger chain), 0056 (numbering).

## Context

Atlas stored a currency code on purchase orders, quotations, sales orders, invoices, receipts and payments, but nothing knew what a
currency was: the code was free text, there was no company currency, no rate, and a journal entry carried its document's currency, so
a trial balance simply listed one block per currency. This slice makes currencies real data and lets a foreign-currency
document post to the ledger in the company's base currency.

## Decision

1. **Catalogue** (`currencies`, migration 0059). A *global* reference table, not tenant-scoped, no RLS: every tenant reads the same
   rows and the application role has `SELECT` only (it is changed by migrations, never by the app). It holds code, English name,
   symbol and the ISO 4217 minor-unit count (JPY 0, EUR 2, KWD 3). Funds codes (CLF, USN...), precious metals, testing and
   "no currency" codes (X..) are left out, and codes withdrawn before this date (BGN since 1 Jan 2026, HRK, ANG, SLL, ZWL...)
   are too. The list is a snapshot that was checked by hand; ISO publishes amendments, so it needs a yearly look. Anything a
   document, rate or company uses must exist in it (foreign keys).
2. **Base currency** is `companies.base_currency` (default `INR`, the value every existing screen already assumed; the migration
   sets it to the currency the company's existing journal entries use, when there are some). It is changed by its own endpoint and
   refused once the company has a posted journal entry in another currency: changing the ledger currency under posted history would
   mix two currencies in one ledger.
3. **Rates** (`exchange_rates`, tenant-scoped, RLS, composite keys). `rate` is `NUMERIC(20,10)` and means **1 unit of
   `from_currency` = `rate` units of `to_currency`**. Example: `USD -> INR 83.5` means 1 USD = 83.50 INR. A row has a
   `rate_date`, a `source` (`manual` or `ecb`) and `created_by` (null for the automatic fetch). The table is **append-only**:
   the app role has `SELECT, INSERT`, and a trigger refuses `UPDATE` and `DELETE` for everyone. A correction is a newer row; for
   one pair and one date the **newest row wins** ("latest per day"). Every insert is audited.
4. **Lookup rule** for `(from, to, date)`; the first that works wins:
   1. same currency: 1;
   2. a **direct** rate `from -> to` or the **inverse** of `to -> from` (`1 / rate`), each the newest row of the newest
      `rate_date <= date`; when both exist the later date wins and the direct rate wins a tie;
   3. **triangulation** through the company base currency, then through EUR (the pivot the ECB publishes against): the rate is
      the product of two legs, each found by rule 2. Triangulation only runs when there is no direct or inverse rate, and the
      stated date is the older leg's.
   If a direct or inverse rate exists it is used even when a triangulated one would be newer (stated, not hidden). Inverses and
   cross rates are computed in `rust_decimal` at full precision and **rounded to 10 places only when stored on a document**.
   No rate on or before the date is a **422** naming the pair and the date; Atlas never falls back to a later date or a guess.
   The answer says which date and which path the rate came from; the UI shows it, so an old rate is visible, not silent. There
   is no maximum age: a rate from a month ago is used if nothing newer exists (the page shows how old).
   Worked example with the recorded ECB payload (EUR->USD 1.0820, EUR->INR 100.0040): `USD -> INR` is
   `100.0040 / 1.0820 = 92.4251...`, by triangulation through EUR.
5. **Conversion** `convert(amount, from, to, date)` multiplies by the looked-up rate and rounds **once**, to the target
   currency's minor units, **half away from zero** ("round half up" for positive amounts, the same strategy as ADR 0043). 100 USD at
   143.50 to JPY is 14,350; 1.005 EUR to KWD with a rate of 0.3 is 0.302 (three places). Exposed as
   `GET /currencies/convert?amount&from&to&date`, `GET /currencies/rate` and a Rust helper used by the documents.
6. **Documents.** Purchase orders, quotations, sales orders, customer invoices and supplier invoices get
   `exchange_rate NUMERIC(20,10) NOT NULL DEFAULT 1 CHECK (> 0)`: **1 document-currency unit in company base-currency units**,
   captured when the document is created (or when its currency changes while it is a draft) from the lookup at the document
   date, or taken from the user's entry. It is `1` when the currency equals the base. A draft's rate can be edited
   (`PUT /currencies/document-rate`, needs the document's own write permission, audited); a trigger refuses any change once the
   document leaves `draft`. An invoice defaults to the rate of the order it bills (the invoice's own entry, if given, wins); it does not look a new rate up.
   Lists and detail pages show the **base equivalent** (`total * rate`, rounded to the base currency's minor units, computed in
   Rust and returned as `base_total`).
   Existing documents keep rate `1` and their currency; a draft that already holds a foreign currency must have its rate set
   before it can be posted: posting a foreign-currency document at rate exactly `1` is refused (a rate of exactly 1 between two
   different currencies is almost always "not set yet").
7. **Posting.** A customer or supplier invoice is posted **in the company base currency**, from the document's *frozen* rate (never
   a fresh lookup). The journal entry's currency is the base currency. The receivable or payable is the converted total; each tax
   line is converted and rounded on its own; revenue (customer invoice) or expense (supplier invoice) takes the **remainder**, so the
   entry balances exactly whatever the rounding. The supplier invoice's GRNI clearing is converted at the **purchase order's** rate
   (the goods receipt valued stock at that rate), so GRNI clears to zero; any difference between order rate and invoice rate
   therefore lands in the purchase expense line instead of being recognised as a foreign-exchange difference. The original amount
   and rate stay on the document (which links to the entry); the journal line carries base amounts only. Goods receipts value stock
   at `quantity * order price * order rate` rounded to 2 places, and stock posting entries are always in the base currency.
   Manual journal entries keep their own currency input (no conversion), defaulting to the base currency in the form.
8. **Rate source.** The European Central Bank's euro foreign exchange **reference rates through Frankfurter**
   (`https://api.frankfurter.dev/v1/latest?base=EUR`), free and key-less, checked with a real request while writing this ADR:
   30 currencies (EUR plus 29), published once per working day around 16:00 CET. **These are daily reference rates, not
   real-time quotes**, and no screen or document may say otherwise; the UI says "daily reference rates, updated on ECB working days".
   They are not a price you can trade at. Currencies the ECB does not publish (for example AED, SAR, KWD, NGN, PKR, BDT) need manual
   rates. The rate's `rate_date` is the date in the payload, not the day we fetched it (the feed repeats a Friday rate over the
   weekend, so the stored date can be older than today).
   - **Opt-in per organisation**, default **off** (`currency_settings.auto_update`), because a self-hosted install must not call
     out unprompted. Enabled in Administration > Currencies ("Update the rates automatically each working day").
   - The **worker** runs the check in its hourly sweep: it fetches **once for all organisations** that opted in and have not yet
     fetched successfully today (UTC), then stores the rows in each organisation's own transaction. A **Fetch now** button calls
     the same code (needs `currency.write`, works even when the automatic switch is off, because the person asked).
   - The fetcher has a connect and total timeout, follows no redirect, reads at most 64 KiB, never panics (every failure is a
     value), accepts only a base of `EUR`, only currencies in the catalogue, and **validates every number**: positive, finite,
     between `0.000001` and `100000000`. One bad number rejects the whole payload (a half-trusted feed is worse than none).
     Numbers are read from the JSON text, not through binary floating point, so `0.83505` is stored as exactly `0.83505`.
     The base URL is read from `ATLAS_RATES_URL` (default the address above) so an operator can point it at a mirror; it is
     operator configuration, not user input.
   - Each attempt writes `currency_settings.last_*` (time, ok or error, message, the rate date) and shows on the page. Rows
     already stored are skipped when the same pair, date and rate exist, so repeated fetches do not bloat the table.
   - The AI never writes or reads rates.
9. **Permissions.** `currency.read` (everyone through `@read`: reading rates and converting is open to anyone who can read) and
   `currency.write` (accountant, admin): add a manual rate, set the base currency, the automatic-update switch, Fetch now.
   Migration 0059 re-seeds the standard roles with the same grants as 0056 plus these.
10. **Web.** One `CurrencySelect` (searchable, "EUR - Euro (€)", the company's base and recently used currencies first) is used
    wherever a currency is chosen. Money is formatted by the currency's own minor units (JPY 0, KWD 3) with the user's locale
    defaults unchanged.

## Not built (read before relying on this)

- **Realised exchange gain or loss.** (Superseded by ADR 0062: settling now books the difference.) Settling a foreign-currency
  invoice with a receipt or payment was **refused (409)** in this slice: a receipt or payment that allocates to an invoice in a currency other than the company base is not accepted, because the
  bank amount would need the settlement-date rate and a gain or loss line. Such invoices can be posted and voided or cancelled
  but not paid in Atlas yet.
- **Unrealised gain or loss / period-end revaluation** of open receivables, payables and foreign bank balances. No account setting
  exists for it.
- Multi-currency bank accounts, foreign-currency ledger accounts, a trial balance or reports in any currency but the base, and
  foreign-currency budgets and cost reports (they keep their own currency code and are not converted).
- Consolidation across companies with different base currencies, translation of statements, hyperinflation accounting.
- Rate rounding rules per country, the direction of a triangulation per legal requirement, and a maximum age for a rate.
- Editing the rate of a quotation, order or invoice **after** it left draft (a new document, or void and re-enter).
- Approval thresholds (workflow and purchasing policy) still compare only in their own currency; a document in another
  currency **fails closed** (every step applies), exactly as before. They are not converted.
- Any expert review. Do not use this for statutory accounts.

## Consequences

- Migration 0059 adds columns with defaults and new tables only (no rewrite, no drop); the previous release keeps working on it
  (its inserts take `exchange_rate 1` and base `INR`).
- Creating a document in a currency other than the base needs a rate for that date (or one typed in); that is a visible 422, not a
  silent 1.
- Posting a foreign-currency invoice changes the entry currency from the document currency to the base currency.
