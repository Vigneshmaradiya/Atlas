# atlas-loadtest

Load generator for Atlas. A developer tool: it is not built into the images. Results and what they mean: `docs/operations/capacity.md`.

## Run it

Easiest, everything on a scratch stack (own Postgres container with 2 CPU / 4 GB on port 55432, own database, release API on 127.0.0.1:3300, torn down after):

```sh
scripts/loadtest.sh smoke      # about 1 minute, 10 users, small data
scripts/loadtest.sh standard   # about 12 minutes, 50 users, medium data
LT_SCALE=100 LT_USERS=200 scripts/loadtest.sh standard   # large data, 200 users
```

Needs Docker, `sqlx` (cargo install sqlx-cli), `psql` is used inside the container. Results land in `$TMPDIR/atlas-loadtest/out-<profile>/`: `summary.md`, `summary.json`, `samples.csv` (API CPU/RSS, Postgres CPU/memory, connections, pool state every 3 s), `api.log`.

Against a stack you started yourself (seeded with `database/seeds/loadtest.sql`, see below):

```sh
cargo run --release -p atlas-loadtest -- --base http://127.0.0.1:3300 --users 50 --duration 120 --warmup 20 --ramp 20 --think-ms 5000 --out out
```

Options: `--users N` (signs in `lt0001@acme.test`.., password `alice-dev`, up to 450), `--duration` seconds measured, `--warmup` (not measured), `--ramp` (users start spread over this time), `--think-ms` mean think time, `--label`. Run it only against a throwaway database: it creates purchase orders, receipts and sales orders. Use the API with `ATLAS_RATE_LIMIT_PER_MIN=0`, otherwise the tenant limit (6000/min) is what you measure.

## Data sizes

`database/seeds/loadtest.sql` (run after `dev.sql` and `dev-native.sql`) with `-v scale=N -v issuer=<ATLAS_PUBLIC_URL>`. It tops up to the target, so you can run 1, then 10, then 100.

| scale | name | purchase order lines | stock movements | journal lines |
|---|---|---|---|---|
| 1 | small | 10,000 | 50,000 | 20,000 |
| 10 | medium | 100,000 | 500,000 | 200,000 |
| 100 | large | 1,000,000 | 5,000,000 | 2,000,000 |

Plus 450 users, 200 products (a few hot ones), 4 warehouses, 400 suppliers, 300 customers; dates spread over about 18 months. It bypasses triggers for speed (the data is valid by construction), so it is for scratch databases only.

## What it does

Each virtual user signs in once and keeps the token (refreshed by signing in again after 12 of its 15 minutes). The mix (weights): home summary 12, purchase order list (paged, sorted, filtered, searched) 20, open a purchase order 12, purchase order flow 6 (create a 3-line draft with an `Idempotency-Key`, approve as another user, receive in full), stock balances 8, stock ledger page of a hot product 8, sales order create and confirm 5, report run 5, global search 10, notifications poll 14.

Timing model: each user keeps a schedule. The next action is due a think time (uniform 0.5x to 1.5x the mean) after the previous one was DUE, so a slow server cannot quietly lower the offered load; how late actions start is reported as schedule lag. A user still waits for its own response (a person does too), so this is a population of people, not an open-loop fixed request rate. Latency is from sending the request to the whole body read. Percentiles come from a log-bucket histogram (about 3% relative error).

A run "passes" when the p95 of reads is at most 1000 ms and errors are at most 1%.

## Purging

Load-test data is kept apart: `database/seeds/loadtest.sql` puts everything in its own company ("Zz Load test company", named to sort
last so finance pages still open on a real company), with codes `LT-`, `LTV`, `LTC` and orders `PO-9...`, and the tool itself only
uses those suppliers, customers and warehouses. It still bulk-loads with triggers off and ledgers are append-only, so there is no
"delete the load-test rows": **drop the throwaway database** (`scripts/loadtest.sh` already tears its own stack down; for a
database you made yourself `DROP DATABASE name WITH (FORCE)`, or `./scripts/reset-dev-db.sh` for the dev one, which also removes
everything else). Never load it into a database whose data you want to keep: databases that already hold the older load-test rows
inside the main company (about 3,000 purchase orders `PO-9...`, warehouses `LT1`-`LT4`) keep them; filter by those codes.
