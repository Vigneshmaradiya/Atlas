# Currencies and exchange rates

Atlas keeps each company's books in one **base currency**. Orders and invoices can be written in any other currency from the
ISO 4217 list; each carries an **exchange rate** to the base currency, and invoices post to the ledger in the base currency.
Design and limits: [ADR 0030](../decisions/0030-multi-currency.md).

**The rates are daily reference rates, not real-time.** The European Central Bank publishes them once on each working day
(around 16:00 Central European Time). They are not a price you can trade at, and weekends repeat Friday's rate.

## Set up

1. **Administration > Currencies** (also under Accounting). Under *Base currency*, check each company's currency. It was chosen
   in the setup wizard. You can change it only while nothing has been posted in another currency; after that the page explains why
   it refuses.
2. Get rates in, either way (or both):
   - **By hand:** *Add a rate*, choose the two currencies from the list, type the rate ("1 USD = 83.5 INR") and its date. Needs
     the `currency.write` permission (accountants and administrators have it).
   - **From the ECB:** tick *Update the rates automatically each working day*, or press *Fetch now*. This is **off by default**:
     Atlas calls out to the internet only when you switch it on or press the button. The page shows when it last tried and what
     happened. The ECB publishes about 30 currencies against the euro; other pairs are worked out through the euro. Currencies the
     ECB does not publish (for example AED, SAR, KWD) need manual rates.
3. Stored rates are never edited or deleted. A new rate for the same pair and day is added as a new row, and the newest wins.

Self-hosting without internet access: leave the automatic update off and enter rates by hand. To use your own mirror of the feed,
set `ATLAS_RATES_URL` for the API and the worker.

## Choosing a currency

Every place that asks for a currency uses the same list. Type a code or a name ("swiss") and pick "CHF - Swiss Franc (CHF)". Your
company's base currency is listed first, then the ones you use most on this device. The list cannot be typed free-hand, so a
mistyped code never reaches the ledger.

## Foreign-currency documents

Example: a UK company (base GBP) buys from a US supplier in dollars.

1. Add a rate: 1 USD = 0.79 GBP, dated today (or fetch the ECB rates).
2. *Purchase orders > New purchase order*. Choose USD as the currency. The page shows the stored rate it would use; leave the
   *Exchange rate* box empty to use it, or type your own.
3. Save. The order's page shows *Exchange rate* and *In base currency* (the total times the rate, rounded to the base currency's
   decimals). Lists show an *In base currency* column.
4. The rate is **frozen** once the order leaves draft. Quotations and sales orders work the same way.

Invoices take the rate of the order they bill. A draft invoice can have its rate changed (*Set exchange rate*); a foreign-currency
invoice still at rate 1 cannot be posted, because that usually means "not set yet". When an invoice is posted, the journal entry
is written in the base currency: receivable or payable at the converted total, each tax line converted and rounded on its own, and
revenue or expense takes the rounding remainder, so the entry always balances.

## Converting an amount

*Convert an amount* on the same page works out any amount between two currencies using the newest stored rate on or before the
date, and says which rate, which date and which route (direct, inverse or through the euro or your base currency) it used. Results
round to the target currency's own decimals: JPY has none, EUR two, KWD three. If no rate exists on or before the date you get an
error, never a guess.

## What is not built yet

- Realised and unrealised exchange gains and losses, and revaluation of open foreign-currency balances. The difference between an
  order's rate and its invoice's rate lands in the expense line.
- **Paying a foreign-currency supplier invoice or collecting a foreign-currency customer invoice** is refused with a message, rather
  than booked at a wrong rate.
- Reports in foreign currencies, and stock valuation in more than one currency (stock is always valued in the base currency).
