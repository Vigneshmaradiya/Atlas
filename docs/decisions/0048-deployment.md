# 0048: Self-hosting kit and free public deployment

Status: accepted for the foundation slice (product plan L1 and L2). Builds on [0029](0029-packaging.md); no hosted CI ([0034](0034-free-local-checks.md)).

## Decision

- **One supported shape: Docker Compose on one machine.** `deploy/docker-compose.yml` runs Caddy, web, API, worker, Postgres and
  Keycloak. Caddy is the single public entry: it gets and renews Let's Encrypt certificates itself when a domain is given
  (`scripts/install.sh --domain`), and serves plain http on localhost otherwise. The web container proxies
  `/api` to the Rust API, so the browser sees one origin for the app. Sign-in (Keycloak) is a second host name, `id.<domain>`,
  because Keycloak must own a whole origin.
- **Images.** The existing `apps/api/Dockerfile` (API and worker in one image; Debian slim runtime, non-root uid 10001, HTTP
  health check, migrations embedded and run on start) and `apps/web/Dockerfile` (Next standalone, non-root, health check) are kept.
  The web app is a Next server, not a static export, because the `/api` rewrite and runtime sign-in settings need a server; serving
  it behind Caddy keeps one public origin with one extra small process. Static hosting (Pages) is therefore not supported.
- **Installer.** `scripts/install.sh` checks prerequisites, writes `deploy/.env` once with `openssl` secrets (mode 600, never
  regenerated: Postgres keeps the first password), pulls or builds images, starts with `--wait`, and optionally creates the first
  administrator by calling `scripts/create-first-admin.sh` from one isolated function. `--dry-run` changes nothing.
- **Backup.** `scripts/backup.sh` (pg_dump of the `atlas` and `keycloak` databases) and `scripts/restore.sh` (typed confirmation).
  Operators schedule it and copy it off the machine.
- **Releases.** `scripts/release-images.sh`, run by the owner with a GHCR token: multi-arch (amd64, arm64) `docker buildx` push.
  No GitHub Actions.
- **Free public hosting.** Documented in [free-hosting.md](../deploy/free-hosting.md): primary Oracle Always Free Arm VM running the
  compose file, fallback an owned machine behind a Cloudflare Tunnel.
- The root `docker-compose.prod.yml` stays as the "bring your own reverse proxy" variant.

## Honest limits

- Single node: no high availability, no automatic failover, no zero-downtime upgrade. Restarts take seconds to a minute.
- Keycloak is a heavy dependency (about 1 GB RAM), so the smallest practical host is 2 GB RAM. The identity design is being
  reworked (ADR 0046); when it lands, `deploy/docker-compose.yml`, `.env.example` and the isolated admin call in `install.sh` change.
- Free tiers can reclaim, pause or expire resources; they are for trials and pilots, not for books without tested backups.
- Verified locally: both images build, the full stack starts healthy through Caddy on localhost, backup and restore round-trip.
  Not verified: automatic HTTPS against real DNS, arm64 builds, a push to GHCR, any free-tier provider.
- Database migrations only move forward; upgrade = back up, change `ATLAS_VERSION`, `docker compose pull && up -d`.
