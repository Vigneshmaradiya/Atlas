# Install Atlas

Atlas runs as five containers from one Compose file: Postgres, Keycloak (sign-in), the API, the background worker and the web
app. Read the status note in the README first: Atlas is not yet declared ready for production business operations.

## Prerequisites

- A Linux server or workstation with Docker Engine 24+ and the Compose plugin (`docker compose version`), 2 GB RAM free.
- `openssl` (for `scripts/install.sh`).
- For anything beyond a trial: two DNS names (for example `atlas.example.com` and `id.example.com`) and a reverse proxy that
  terminates TLS in front of ports 8081 (web) and 8180 (Keycloak).

> **Preferred kit (ADR 0048):** `./scripts/install.sh [--domain atlas.example.com] [--admin "Org" email]` uses `deploy/docker-compose.yml`
> (adds Caddy with automatic HTTPS), and `scripts/backup.sh` / `scripts/restore.sh`. The steps below describe the older root
> `docker-compose.prod.yml` stack (bring your own reverse proxy); its `.env` is no longer written by `install.sh`
> (copy `.env.production.example` and replace the `CHANGE_ME_*` values yourself).

## Quickstart

Get the code or a release bundle (`atlas-compose-<version>.tar.gz` from the GitHub release), then in that directory:

```sh
./scripts/install.sh                    # writes .env with random secrets (mode 600); refuses to overwrite one
docker compose up -d                    # pulls images, starts everything; first start takes a minute or two
./scripts/create-first-admin.sh "Acme Ltd" you@example.com
```

For a real host pass your public URLs: `./scripts/install.sh https://atlas.example.com https://id.example.com`.
Building from a source checkout instead of pulling: `COMPOSE_FILE=docker-compose.prod.yml:docker-compose.build.yml docker compose up -d --build`.

## First login and the first organisation

`create-first-admin.sh` creates the user in Keycloak, then the organisation (tenant), the standard
roles and links the user as `admin`. It prints a temporary password. Open the web URL (default http://localhost:8081), sign in,
and set a new password when asked. The setup wizard (Administration > Setup) then asks for the organisation name, country,
currency, fiscal year start and an industry pack, and creates the company, chart of accounts, periods, units and warehouse.
From there the administrator invites colleagues in the app (Administration > Invitations). Run the script again for each
further, separate organisation.

The Keycloak admin console is at the Keycloak URL (default http://localhost:8180); the login is printed by `install.sh` and kept
in `.env`. That account manages identity only; it has no access to Atlas data.

## How migrations run

The API applies pending database migrations itself, before it listens (the SQL files are compiled into the binary). The worker
and web containers wait for the API to be healthy. There is nothing to run by hand, and an upgrade applies new migrations
automatically. Migrations only move forward: take a backup before upgrading (below).

## Backup and restore (Postgres)

```sh
docker compose exec -T postgres pg_dump -U atlas -Fc atlas    > atlas-$(date +%F).dump      # business data
docker compose exec -T postgres pg_dump -U atlas -Fc keycloak > keycloak-$(date +%F).dump   # users and passwords
```

Restore into an empty stack (new volume), stopping the writers first:

```sh
docker compose up -d postgres && docker compose stop api worker web keycloak
docker compose exec -T postgres dropdb   -U atlas --if-exists atlas
docker compose exec -T postgres createdb -U atlas atlas
docker compose exec -T postgres pg_restore -U atlas -d atlas --no-owner < atlas-2026-01-01.dump
# same for keycloak (dropdb/createdb/pg_restore with the keycloak dump), then:
docker compose up -d
```

Test a restore on a spare machine before you need it. Keep `.env` in your secret store: without `POSTGRES_PASSWORD` and the
other secrets the dumps are not enough to rebuild the stack.

## Upgrade

1. Read the release notes. 2. Back up (above). 3. Set `ATLAS_VERSION` in `.env` to the new tag.
4. `docker compose pull && docker compose up -d`. Migrations run on the API's start; `docker compose logs api` shows them.
5. To roll back, restore the backup and set the old `ATLAS_VERSION`; a migrated database cannot be rolled back in place.

The Keycloak realm is imported only on the first start. Realm changes in a later release are made in the admin console.

## Security checklist

- [ ] `.env` is mode 600, not in version control, and backed up somewhere safe. Every secret in it was generated, none is a default.
- [ ] TLS in front of web and Keycloak (reverse proxy such as Caddy or nginx). The stack itself speaks plain HTTP, and
      binds only to 127.0.0.1 unless you set `ATLAS_BIND=0.0.0.0`. Use `https://` values for `ATLAS_WEB_URL` and `ATLAS_KEYCLOAK_URL`.
- [ ] Postgres and the API are not published to the host; keep it that way. Firewall everything except 443.
- [ ] Change the Keycloak admin password after first login, and give the admin account MFA. Consider turning on MFA and password
      policy for the `atlas` realm.
- [ ] Pin `ATLAS_VERSION` to a release tag and upgrade deliberately.
- [ ] Schedule the backups above, store them off the machine, and rehearse a restore.
- [ ] `ATLAS_WEBHOOKS_ALLOW_HTTP` is never set (it lets webhooks reach private networks).
- [ ] Keep the host and Docker up to date.

## Known limits

- The Keycloak URL in `.env` must be reachable from the API container, because the API uses it to create users. A DNS name is.
  With the default `localhost` URLs sign-in works, but creating users from the Atlas UI does not.
- The web image proxies `/api` to the host name `api` (the Compose service). Only the sign-in settings are runtime
  configuration; see [ADR 0029](../decisions/0029-packaging.md).
