# Finance and period close

**Who:** accountants. Posting needs a second person.

> Finance is a **foundation slice**. Its rules are neutral defaults that no accountant or tax adviser has reviewed, and Atlas makes no
> claim that any country's accounting or tax rules are met. Have a qualified person review your set-up before relying on the books.

## Set up once per company

1. **Finance > Accounts**: the chart of accounts (the setup wizard creates a starter one). Header accounts group others and take no
   postings; an account's code and type cannot change once created.
2. **Finance > Periods**: fiscal periods. Entries can only be posted into an open period covering their date. **New period**,
   **Close**, **Reopen** (reopening needs its own permission and is recorded).
3. **Finance > Finance settings**: pick the company, then under *Account mapping* the payable, GRNI, expense and bank accounts, and
   under *Stock posting rules* choose **Suggest from starter chart** and adjust. Choose **Save settings**. Without the mapping, posting a
   supplier invoice is refused.

## Journal entries

**Finance > Journal entries**, new entry: balanced debits and credits in one currency, saved as a draft. Someone else chooses
**Post**. A posted entry cannot change; correct it with **Reverse**. Document numbers (JE-, CI- and so on) have no gaps per
company and year.

## Supplier and customer side

[Procure to pay](procure-to-pay.md) and [Quote to cash](quote-to-cash.md) end in postings here: supplier invoices, **Payments**,
**Customer invoices**, **Receipts**, **Payables aging**, **Receivables aging**, **Customer statement**.

## Statements

**Finance > Trial balance**, **Profit and loss**, **Balance sheet**, **Cash flow**: pick the company and dates (optionally a comparison
period). Only posted entries count; amounts are in the base currency. Click an account to see the posted lines behind it. They are
not statutory formats for any country, and there is no year-end close.

## Tax

**Finance > Tax codes**: rates, groups, exemptions and the accounts tax posts to. **Load illustrative presets** adds examples only.
The page says it makes no compliance claim. **Finance > Tax summary** adds tax on posted customer (output) and supplier (input)
invoices for a date range.

## Currencies and revaluation

Set up rates under **Administration > Currencies** ([guide](../user/currencies.md)). Paying or collecting a foreign invoice at a
different rate than it was booked at books the difference to the exchange gain or loss account (set both in Finance settings).
**Finance > Revaluation**: choose the company and the last day of the month, read the preview, then **Post revaluation**. It writes
one entry that day and its exact reversal the next; a day can be revalued once.

## Closing a period

There is no one-button close. A sensible order: post or cancel every draft dated in the period, run the trial balance, post
revaluation if you hold foreign-currency invoices, then **Finance > Periods > Close** for the period. Closed periods take no new
entries. A fiscal year (Administration > Companies) closes only when all its periods are closed.

## Common mistakes

- **"No open period".** Open or create a period covering the date.
- **Wrong account type in Finance settings.** The payable must be a liability, the bank an asset.
- **Editing instead of reversing.** Posted entries are final.
- **Foreign payment refused.** Add the exchange gain and loss accounts and the day's rate.
