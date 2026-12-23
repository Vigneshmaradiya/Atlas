# Ask Atlas and the glossary

**Who:** an administrator switches Ask Atlas on; everyone with report permission can use it. The glossary is written by whoever
holds the glossary permission.

> Ask Atlas is a **foundation slice** and optional. It is off by default and Atlas works fully without it. It never changes data.
> How well a real model answers has not been measured, so check what matters.

## What it is

A question box (the sparkle button in the top bar, or **Reports > Ask Atlas**). It answers with the same read-only lookups the
screens use, sees only what the person asking may see, and **lists every lookup it made** so you can check the answer. Each
question and answer is recorded in the audit log, and monthly and hourly limits cap use.

## Without a model

Until an AI model is configured, free-form questions are not available (the page says so). It offers **rule-based examples** that run
ordinary reports, which you can pin to Home or add to a dashboard.

## Switch it on (administrator)

**Administration > AI assistant**: choose a provider (or Custom model), paste its API key and press Connect to see the models, pick one
and test it. The key is encrypted before it is saved and is never shown again; operators can instead name a server variable that
starts with `ATLAS_AI_KEY_`. Set the limits, switch it on and save (`docs/operations/ai.md`). Understand first that, once on,
the question and the records it reads go to the provider you chose.

## Use it

1. Open Ask Atlas and type a question such as "Which products are below their reorder level?". Use the data-source chips to
   limit it (Purchasing, Stock, Finance).
2. Press Enter or the send button. Open the steps to see which lookups ran.
3. **Pin to Home** keeps the answer as a tile; **Add to dashboard** puts it on a dashboard
   ([Reports and dashboards](reports-and-dashboards.md)).

## The company glossary

**Reports > Glossary**: definitions of your terms and metrics ("active customer", "gross margin") in one document with a history.
Ask Atlas reads the current version so its answers use your words.

- **Write the glossary** (first time) or **Edit**, then **Save new version**, optionally noting what changed.
- **History** lists versions; **Compare versions** shows the difference between two.
- Another organisation never sees yours.

## Common mistakes

- **Treating an answer as audited.** Check the listed lookups, and the numbers on the real report.
- **Expecting it to change things.** It has no write tools.
- **A key typed into the settings page.** Enter the variable's name, not the key.

## What Ask Atlas can use

Besides your reports, Ask Atlas can search records by number or name (only kinds you may read) and read this user guide, so it can answer "how do I…" questions as well as numbers. It can take up to 24 steps for one question, so you can ask for several things at once, for example "compare this quarter's purchasing with sales and tell me which suppliers grew". It never changes anything, and a narrowed question (data-source chips) cannot search other records.

## Usage and cost

Administration → AI usage and cost is the dashboard. It shows questions, model calls, tokens and an estimated cost for the last 7, 30, 90 days or year, as a daily chart, by person and by model, and by connection. Filter it to one person or one model. Providers do not report prices, so under "Models and prices" enter what your provider charges per million input and output tokens for each model, in your own currency; a default price in the AI settings covers any model without its own. Name the connection in the AI settings (for example "Production key") and a change of key or provider appears as a separate line. It is an estimate; the provider's own bill is the truth.
