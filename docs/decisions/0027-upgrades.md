# 0027: Upgrades for self-hosted installs (versioning, explicit migrations, `atlas upgrade`)

Status: accepted for the foundation slice (product plan N5), by the product owner's instruction.
Source: `docs/strategy/product-plan.md` (N5), `docs/architecture/system-design-checklist.md`.

## Context

An organisation that runs Atlas itself must move to a newer version with one small command, keep its data, and see almost no
downtime. Until now an upgrade was "pull images, `up -d`": the API applied migrations while starting, nothing said which version
ran, nothing stopped a downgrade or an edited migration, and a failed upgrade had no defined way back.

## Decision

1. **One version.** `[workspace.package] version` in `Cargo.toml` (0.1.0) is the single source. `GET /version` (public, no
   tenant data) returns `version`, `git_sha` (only when `ATLAS_GIT_SHA` was set at build time), `schema_version` (highest applied
   migration) and `min_schema_supported`, the number in `database/migrations/.baseline`. The web footer shows it.
2. **Migrations are an explicit step.** `atlas-api migrate` applies pending migrations and exits (needs only `DATABASE_URL`),
   printing each with its time. It reuses sqlx's runner, which already (a) takes a Postgres advisory lock, so two instances
   cannot race, (b) runs each migration in its own transaction, so a failed one leaves nothing applied, (c) refuses a database
   that holds a migration the binary does not know, or whose stored checksum differs from the embedded file. We keep those
   rules and add a read-only pre-check so the refusal is a plain sentence, not an sqlx error code. `ATLAS_AUTO_MIGRATE`
   (default `true`, so existing installs behave as before) lets the upgrade script run the services with `false` and migrate
   itself. With `false` the API still performs the downgrade/edit checks and stays "not ready" until the schema is current.
3. **Forward-only, expand then contract.** Migrations are never reversed. To let old and new code run against the same schema
   during a rolling update, every migration newer than the baseline must be backward compatible with the previous release
   (add, do not remove). Destructive changes ("contract") ship one release later, after nothing reads the old shape.
   `scripts/check-migrations.sh` (part of `scripts/check.sh`) flags the risky statements; `-- atlas:contract-ok <reason>`
   acknowledges one on purpose. It is a lint over text, not an SQL parser: it can miss things and can be over-cautious.
4. **`scripts/upgrade.sh`** (`atlas upgrade`) for the `deploy/` Compose install: preflight, backup that is verified, previous
   image tags recorded, pull, migrate from the new image in a one-off container, recreate services one at a time, wait for
   `/readyz` and `/version`. After a failure it states what state the database is in and rolls back by restoring the
   pre-upgrade backup and the previous tags. Rollback is a restore, never a reverse migration, so data written after the
   backup is lost; the script says so. Because a binary refuses a database newer than itself (point 2), the previous images
   are only put back on the same database when the upgrade applied no migrations.
5. **Tested.** `scripts/test-upgrade.sh <ref>` builds a scratch database at an older ref's schema with seed data, migrates with
   HEAD, starts the API and checks `/readyz` and `/version`. It is a step of the release checklist.

## Consequences

- Near-zero downtime depends on the expand/contract discipline, which a lint only partly enforces; review still matters.
- The old version keeps serving during an upgrade only because it is already running: if it restarts after the migrations it
  refuses the newer schema, so a failed upgrade that applied migrations ends in fix-forward or restore, not a quick swap-back.
- With one API container there is a gap while it is recreated (measured about a second per replaced service on a laptop scratch
  stack, see upgrades.md). Several API instances could roll without a gap; the script does not implement that and it is not measured.
- The baseline file moves forward only when a release deliberately raises the minimum supported starting schema.
- No new dependency. The worker is not changed: it never migrated.
