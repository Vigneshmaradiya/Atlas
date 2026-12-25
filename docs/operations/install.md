# Install Atlas

Atlas runs as four containers from one Compose file: Postgres, the API, the background worker and the web app (the kit in
`deploy/` adds Caddy for HTTPS). Atlas signs people in itself (ADR 0021, 0051); there is no separate identity service. Read the
status note in the README first: Atlas is not yet declared ready for production business operations.

## Prerequisites

- A Linux server or workstation with Docker Engine 24+ and the Compose plugin (`docker compose version`), 1 GB RAM free.
- `openssl` (for `scripts/install.sh`).
- For anything beyond a trial: one DNS name (for example `atlas.example.com`) pointing at the server.

## Quickstart (the deploy kit, ADR 0023)

```sh
./scripts/install.sh                                              # local trial on http://localhost:8081
./scripts/install.sh --domain atlas.example.com --admin "Acme Ltd" you@example.com   # public host, automatic HTTPS
```

It writes `deploy/.env` (mode 600) with random secrets and a token signing key, pulls the images (or builds them with
`--build`), starts the stack through `deploy/docker-compose.yml` and, with `--admin`, creates the first organisation. Re-running
is safe: an existing `deploy/.env` is kept. Use `--dry-run` to see what would happen. While the images are not published
(the pull is refused), the script says so and builds them from your checkout; the first build compiles the Rust API and needs
more memory than running it does (the amount was not measured; a 1 GB server will likely fail to build it). A rebuild with the Docker cache warm took about two minutes on the test machine.

Free try-outs: [Deploy for free](../deploy/deploy-for-free.md) ranks the ways (Codespaces, `./scripts/quickstart.sh` on your computer, an Oracle Always Free VM
with `install.sh --demo`), and `./scripts/smoke.sh <url>` checks a running install from outside (it makes a test organisation only in demo mode, where it expires, or when you add `--create`; the run prints how to remove it). `install.sh --demo [--demo-days N] [--trust-proxy N] [--mem-gb N]`
turns on demo mode (see [organisations.md](../deploy/organisations.md#demo-mode)); the PG_*/ATLAS_DEMO* settings are documented in `deploy/.env.example`.

If you bring your own reverse proxy, use the root `docker-compose.prod.yml` instead: copy `.env.production.example` to `.env`,
replace the `CHANGE_ME_*` value, append an `ATLAS_SIGNING_KEY` line (the comment in the file shows the command), and run
`docker compose up -d`. Building from a source checkout: `COMPOSE_FILE=docker-compose.prod.yml:docker-compose.build.yml docker compose up -d --build`.

## First login and the first organisation

`scripts/create-first-admin.sh "Acme Ltd" you@example.com` creates the organisation (tenant), the standard roles and the
administrator, then prints a link valid for 30 minutes. Open it and choose a password. No password is printed or stored by the
script. The setup wizard (Administration > Setup) then asks for the organisation name, country, currency, fiscal year start and
an industry pack, and creates the company, chart of accounts, periods, units and warehouse. From there the administrator
invites colleagues in the app (Administration > Invitations) or adds them (Administration > Users). Run the script again for
each further, separate organisation.

Accounts that already existed from before Atlas signed people in itself (ADR 0025) have no password. The administrator opens
Administration > Users > Copy reset link and hands the link over; for the first administrator, run `create-first-admin.sh` with
their email and it prints the link instead of creating an organisation. Choosing a password turns the account into a normal one.

## Upgrading an install that used the old sign-in service

Atlas used to run a separate identity service (ADR 0025 removed it). To move such an install: back up, update the checkout (or take
the new release), run `./scripts/install.sh` again (it keeps your secrets and adds the missing `ATLAS_SIGNING_KEY` to
`deploy/.env`), then run `./scripts/create-first-admin.sh "Your organisation" admin@example.com` with the administrator's email:
because that account already exists, it prints a reset link instead of creating an organisation. Open it, choose a password, and from
Administration > Users use Copy reset link for everyone else. `ATLAS_WEB_URL` becomes the token issuer, so set it to the address
people will use from now on before anyone signs in. The old identity database, if it is in your Postgres volume, is no longer used
and can be dropped.

## How migrations run

The API applies pending database migrations itself, before it listens (the SQL files are compiled into the binary). The worker
and web containers wait for the API to be healthy. There is nothing to run by hand, and an upgrade applies new migrations
automatically. Migrations only move forward: take a backup before upgrading (below).

## Backup and restore (Postgres)

```sh
./scripts/backup.sh [directory]          # writes atlas-<date>.dump; keep it AND deploy/.env somewhere off this machine
./scripts/restore.sh backups/atlas-<date>.dump   # asks you to type the database name (atlas), then replaces the database
```

By hand (the root `docker-compose.prod.yml` stack):

```sh
docker compose exec -T postgres pg_dump -U atlas -Fc atlas > atlas-$(date +%F).dump
docker compose up -d postgres && docker compose stop api worker web
docker compose exec -T postgres dropdb   -U atlas --if-exists atlas
docker compose exec -T postgres createdb -U atlas atlas
docker compose exec -T postgres pg_restore -U atlas -d atlas --no-owner < atlas-2026-01-01.dump
docker compose up -d
```

Test a restore on a spare machine before you need it. Keep the `.env` in your secret store: without `POSTGRES_PASSWORD` and
`ATLAS_SIGNING_KEY` the dump is not enough to rebuild the stack.

## Upgrade

Read the release notes (`CHANGELOG.md`), then:

```sh
./scripts/upgrade.sh --check     # what is running, what is available, pending migrations
./scripts/upgrade.sh             # upgrade: verified backup, migrate, replace services one at a time, verify
./scripts/upgrade.sh --rollback  # undo it: restores the backup taken first (entries made since are lost)
```

What each step does, downtime, failure handling and the rules for migrations: [upgrades.md](upgrades.md). The by-hand way (the
root `docker-compose.prod.yml` stack) is: back up, set `ATLAS_VERSION`, `docker compose pull && docker compose up -d`; migrations
run when the API starts. A migrated database cannot be rolled back in place, only restored from a backup.

## Security checklist

- [ ] The `.env` is mode 600, not in version control, and backed up somewhere safe. Every secret in it was generated, none is a default.
- [ ] TLS in front of the web app (the deploy kit's Caddy, or your own reverse proxy). The stack itself speaks plain HTTP, and
      binds only to 127.0.0.1 unless you set `ATLAS_BIND=0.0.0.0`. Use an `https://` value for `ATLAS_WEB_URL`.
- [ ] `ATLAS_WEB_URL` (the token issuer, ADR 0021) is never changed once people have accounts.
- [ ] Postgres and the API are not published to the host; keep it that way. Firewall everything except 443.
- [ ] Pin `ATLAS_VERSION` to a release tag and upgrade deliberately.
- [ ] Schedule the backups above, store them off the machine, and rehearse a restore.
- [ ] `ATLAS_WEBHOOKS_ALLOW_HTTP` is never set (it lets webhooks reach private networks).
- [ ] `ATLAS_SECRETS_KEY` (64 hex characters; `install.sh` generates it into `deploy/.env`) is backed up with that file. Without it an AI provider key or the SMTP password cannot be stored (see `docs/operations/ai.md`, `docs/operations/email.md`); the API and the worker both get it from this file.
- [ ] `ATLAS_AI_ALLOW_PRIVATE` is unset unless administrators are trusted and use a local model on the private network (Connect and Test only; see `docs/operations/ai.md`).
- [ ] `ATLAS_EMAIL_ALLOW_PRIVATE` is set only for a trusted internal mail relay (see `docs/operations/email.md`).
- [ ] Keep the host and Docker up to date.

## Known limits

- No MFA, SSO or email sending yet: password resets are links an administrator copies (Administration > Users).
- The web image proxies `/api` to the host name `api` (the Compose service); see [ADR 0023](../decisions/0023-deployment.md).
