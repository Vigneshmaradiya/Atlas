# Upgrading Atlas

For people who run Atlas from the `deploy/` Compose kit. Design and reasons: [ADR 0027](../decisions/0027-upgrades.md).

## The short version

```sh
./scripts/upgrade.sh --check        # what is running, what is available, which migrations are pending
./scripts/upgrade.sh                # upgrade (asks once); --to v0.2.0 picks a tag; --yes skips the question
./scripts/upgrade.sh --dry-run      # print the plan, change nothing
./scripts/upgrade.sh --rollback     # undo the last upgrade (restores its backup)
```

Run it from the checkout you installed from (`scripts/install.sh` made `deploy/.env` there). Check the version any time with
`GET /api/version` or the line at the bottom of the web menu.

## What happens

1. **Checks** (nothing changes): the services run and `/readyz` is ok, Postgres answers, free disk is at least twice the
   database size.
2. **Pull** the new images and ask the new image what it needs (`atlas-api version`, `atlas-api migrate --dry-run`). A new version
   that refuses your database (it is older than the database, or a migration was edited) stops the upgrade here.
3. **Backup** with `scripts/backup.sh`, then verify it (the file is not empty and `pg_restore --list` reads it). No verified
   backup, no upgrade. `--no-backup` exists but is refused unless you also say `--i-have-a-backup`.
4. The previous images are kept under a local tag `pre-upgrade-<time>` and the facts needed to go back are written to
   `deploy/.upgrade-state`.
5. **Migrate** with `atlas-api migrate` in a one-off container from the new image. The old version keeps serving meanwhile; that is
   why migrations must be additive (below). A Postgres advisory lock means two migrators cannot race, and each migration is one
   transaction: a failing migration leaves nothing behind, earlier ones in the same run stay applied. Right after it, the script
   runs `atlas-api audit backfill` (idempotent) to chain existing ledger history ([audit-chain.md](audit-chain.md)); a failure there only warns.
6. **Replace** `api`, then `worker`, then `web`, one at a time; Postgres and the proxy are not touched. The services are started with
   `ATLAS_AUTO_MIGRATE=false` because step 5 already migrated.
7. **Verify**: within `--timeout` seconds (180) `/version` reports the new version and schema, `/readyz` is ok, the web app answers
   and reaches the API, and the proxy runs. Only then `deploy/.env` is pinned to the new tag.

Each step prints what it does. Old backups: the newest 5 are kept; `--prune` deletes the rest after a successful upgrade.

## Downtime, honestly

Measured on a scratch stack on a laptop (Docker/OrbStack, a seed-sized database, one trivial migration): polling `/api/readyz`
through the proxy every 0.2 s during two upgrades, 2 of about 75 and 3 of 71 requests failed (500 or 502, while `api` and `web`
were replaced), so "about a second per replaced service" there. Treat that as a floor. It does not include slow migrations: each
migration runs while the old version keeps serving, but a migration that locks a busy table blocks that table's writers for as
long as it holds the lock, and a big backfill takes as long as it takes. The backup of a large database also takes time (before
anything changes). Nothing was measured on a large database.

With one `api` container there is a gap while it restarts (the figure above). A rolling update without a gap needs at least
two `api` instances and something in front that sends requests only to ready ones. `upgrade.sh` does not implement that, and
we have not measured it on the kit, so we make no zero-downtime claim. The intended shape for high availability is several `api`
instances behind your own load balancer, `atlas-api migrate` once, then replace the instances one by one.

## When something fails

- **Before the migration** (checks, pull, backup): nothing was changed. Exit 1, with the reason.
- **During the migration** (exit 3): the failed migration left nothing behind; earlier migrations of that run stay applied.
  No service was replaced, and the running version keeps serving **as long as it is not restarted**: Atlas refuses to start on a
  database that is ahead of it, so a restarted old version (container restart, host reboot) will not come up. Fix the cause and
  run again, or `--rollback` to restore the backup.
- **After the migration, new version does not come up** (exit 4): if the upgrade applied migrations the previous version cannot
  start on that database, so the script does **not** swap it back; it tells you the state and the two ways forward (fix and
  run again, or `--rollback`). If the upgrade had no migrations, the script puts the previous images back by itself.
- **`--rollback`** restores the pre-upgrade backup and starts the previous images. Migrations are forward-only, so this is a
  restore: **everything entered after the backup is lost.** It asks you to type `restore`. `--rollback --images-only` starts the
  previous images without touching the database; it is only allowed when that upgrade applied no migrations.
  Afterwards `deploy/.env` pins the local `pre-upgrade-...` tag; `--to <tag>` on the next upgrade replaces it.
- All of these were run on a scratch stack: a failing second migration (exit 3, first one stayed applied, failed one left nothing),
  a new version that did not become healthy after a migration (exit 4, no swap-back), `--rollback` (data entered after the backup
  and the new table were gone, previous version running) and `--rollback --images-only` (refused after a migration).

An install from before versions existed has no `/version`: the script reads its schema from the database, uses `/health` for
readiness, and shows its version as "unknown (older build)".

`--check` pulls the new images (with tag `latest` that moves your local `latest`); it changes nothing else, but a plain
`docker compose up` afterwards would start the new images without the safety backup. Prefer `upgrade.sh` for all of it.

## Environment

| Variable | Default | Meaning |
|---|---|---|
| `ATLAS_AUTO_MIGRATE` | `true` | The API applies pending migrations as it starts. `false`: it only checks (still refuses a database newer than itself or with an edited migration) and stays "not ready" until `atlas-api migrate` has run. |
| `ATLAS_GIT_SHA` | build argument | The commit shown by `/version`; `release-images.sh` sets it. |

`atlas-api migrate [--dry-run]` and `atlas-api version` work in any image: `docker compose -f deploy/docker-compose.yml run --rm --no-deps api atlas-api migrate`.

## Rules for contributors: expand, then contract

Old and new code run against the same database during an upgrade: the old version keeps serving while the migrations run and
while instances are replaced one by one. So a migration must work for the **previous release** as well as the new one. (A
*restarted* old version refuses a newer database; that is the downgrade guard, and why rollback is a restore.)

- **Expand** (this release): add tables, add nullable columns or columns with a default, add indexes on tables created in the
  same migration, add constraints as `NOT VALID` then validate later, backfill with `UPDATE`.
- **Contract** (a later release, once nothing reads the old shape): drop columns and tables, rename (add new, copy, switch,
  drop old), change types, set `NOT NULL` after a backfill.
- Never edit an applied migration (the API refuses to start: checksum). Fix forward with a new number.
- Migrations run inside one transaction each (sqlx default; none uses `-- no-transaction`, a test enforces it). That means
  `CREATE INDEX CONCURRENTLY` is not possible in a migration, so an index on an existing big table blocks writes while it builds.

`scripts/check-migrations.sh` (run by `scripts/check.sh`) reads every migration numbered above `database/migrations/.baseline` and
flags `DROP TABLE`, `DROP COLUMN`, `RENAME`, `ALTER COLUMN ... TYPE`, `SET NOT NULL` without a default or backfill, `CREATE INDEX`
on a table the file does not create, and `no-transaction`. It is a text lint, not an SQL parser: it can miss things and flag
harmless ones. When a flagged change is deliberate, put `-- atlas:contract-ok <reason>` on a line of that file; the reason is
reviewed in the pull request. The baseline file holds the migration number from which the rules apply (and what `/version`
reports as `min_schema_supported`); raise it only in a release that deliberately stops supporting older starting points.
Fixtures: `scripts/tests/check-migrations.test.sh`.

## Testing an upgrade

`scripts/test-upgrade.sh <git-ref>` (the previous release tag): builds a scratch database at that ref's schema with its dev
seed, runs this checkout's `atlas-api migrate`, starts the API on the result and checks `/readyz` and `/version`. It is a step of
the [release checklist](release-checklist.md).
