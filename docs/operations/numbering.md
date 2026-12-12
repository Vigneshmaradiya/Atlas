# Document numbering and fiscal years

What exists (ADR 0056, product plan O2 and Q2). **No compliance claim for any country; no accountant or auditor has reviewed it.**
Which series a country requires, and in what format, is a country pack's business.

## The rule

- A company has **fiscal years** (`2026`, or `2026-27` when the year does not start on 1 January). Years of one company never
  overlap. A gap between two years only produces a warning in the list.
- A legal document can only be **posted** if its date falls inside an **open** fiscal year of its company. Otherwise the API
  answers 409 with the date and the company name.
- At posting, the document takes the next number of its series: `<prefix>-<year label>-<sequence, at least 6 digits>`, one series
  per company, document type and fiscal year, each starting at 1.

| Document | Prefix | Date that picks the year |
|---|---|---|
| Customer invoice | `CI` | invoice date |
| Credit note (voiding a posted invoice) | `CN` | date of the reversing entry |
| Journal entry (also those written by subledgers and stock posting) | `JE` | entry date |
| Customer receipt | `RC` | receipt date |
| Supplier payment | `PAY` | payment date |
| Supplier invoice (internal booking number) | `SI` | invoice date |

Everything else (orders, deliveries, receipts of goods, stock documents, quotations) keeps `PREFIX-000001` per company and never
restarts.

A **draft** shows `DRAFT-<12 characters>` and uses no number. The number is assigned inside the posting transaction, under the
row lock of the counter, so a posting that fails or is rolled back gives its number back: there is no gap. Postings of one
series queue behind each other (the price of no gaps). A posted, voided or cancelled document keeps its number for ever; the
correction is a reversal or credit note, which takes new numbers of its own.

## Existing data

Numbers issued before this was installed (`CI-000001`) are never changed. Drafts that already existed keep the number they had.
New postings continue in the year-aware series beside them. The migration builds one fiscal year per company from its existing
accounting periods (twelve months from the first period's start; periods are linked to their year).

## Fiscal years in practice

Administration > Companies shows the years: add the next one (dates optional: it follows the latest), close, reopen.
- Closing is refused while any accounting period inside the year is open (close the periods first: Finance > Periods).
- Closing and reopening are audit entries. Reopening needs `period.reopen`; creating and closing need `period.close`.
- Creating an accounting period links it to the year that contains it; with no year around, the year containing its start is
  created (from the organisation's fiscal-year start month, January if none). A period may not straddle an existing year's
  boundary; one that fits no creatable year stays unlinked and cannot be posted into until a fiscal year exists.
- API: `GET/POST /fiscal-years`, `POST /fiscal-years/{id}/close`, `POST /fiscal-years/{id}/reopen`.

## Proof: `atlas-api audit numbering`

```sh
DATABASE_URL=... atlas-api audit numbering [--tenant <id|slug>] [--company <id>] [--json]
```

For every legal series and fiscal year it parses the numbers from the documents and checks that they are exactly `1..N`, where
`N` is the counter, with no number missing, none above the counter and none used twice (compared as integers, so
`JE-2026-000003` and `JE-2026-0000003` count as the same number, which the unique index cannot see). Because it compares with the
counter, deleting the **last** document is found too. Exit code 1 on any exception; `--json` prints the full report. The same
report is `GET /audit/numbering/status` (permission `audit.read`) and the panel on Administration > Ledger integrity. Legacy-format
numbers are counted, not reported as exceptions.

Limits: it reads the database as it is; whoever can rewrite both the documents and the counter can hide a gap (the hash chain of
ADR 0055 covers posted journal entries, and its head can be exported). Old and new series are not compared with each other.
