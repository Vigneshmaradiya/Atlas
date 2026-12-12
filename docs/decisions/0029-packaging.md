# 0029: Packaging and installation

Status: accepted. Organisations install Atlas with Docker Compose from published images; see [install guide](../operations/install.md).

## Decision

- **Images on ghcr.io**, built locally with `docker compose -f docker-compose.prod.yml -f docker-compose.build.yml build` and pushed with `docker push` (no hosted CI: ADR 0034): `ghcr.io/<owner>/atlas-api` (contains `atlas-api` and
  `atlas-worker`, one build) and `ghcr.io/<owner>/atlas-web`. The registry needs no extra account (GitHub token), is free for public
  repositories, and sits next to the source. Tags: the version, and `latest` for non-prerelease versions.
- **Migrations run when the API starts** (they are embedded in the binary by `sqlx::migrate!`, as in development). Worker and web
  wait for the API's health check. No separate migrate job: one writer, one place, nothing to forget on upgrade.
- **Web config.** Since 0051 the browser needs no runtime settings (the placeholder substitution and `docker-entrypoint.sh` are gone), so one
  image serves every organisation. `/api` is proxied to `http://api:3000` by a Next rewrite, which is
  fixed at build time (build argument `ATLAS_API_URL`); it keeps the browser same-origin, so the API still needs no CORS.
- **Next standalone output**, enabled only by `ATLAS_STANDALONE=1` (the Dockerfile), so development and CI builds are unchanged.
- **Identity** was an external identity provider with its own database when this was written; Atlas now signs people in itself
  ([0046](0046-native-identity.md), 0051).
- **No default secrets.** `scripts/install.sh` generates every secret; Compose refuses to start if one is unset.
  Ports bind to 127.0.0.1 by default; TLS is the operator's reverse proxy.
- First organisation: `scripts/create-first-admin.sh` (SQL using `atlas_seed_standard_roles`, since 0051 with a one-time link to choose a password), because tenants are
  created by an owner connection, not by the app role ([0001](0001-tenant-isolation-rls.md)). The guided in-app setup is [0037](0037-onboarding.md).

## Consequences and limits

- There is no release workflow (ADR 0034); the images were built and the stack started locally only.
- No Kubernetes or Helm chart yet.
