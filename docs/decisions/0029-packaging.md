# 0029: Packaging and installation

Status: accepted. Organisations install Atlas with Docker Compose from published images; see [install guide](../operations/install.md).

## Decision

- **Images on ghcr.io**, built locally with `docker compose -f docker-compose.prod.yml -f docker-compose.build.yml build` and pushed with `docker push` (no hosted CI: ADR 0034): `ghcr.io/<owner>/atlas-api` (contains `atlas-api` and
  `atlas-worker`, one build) and `ghcr.io/<owner>/atlas-web`. The registry needs no extra account (GitHub token), is free for public
  repositories, and sits next to the source. Tags: the version, and `latest` for non-prerelease versions.
- **Migrations run when the API starts** (they are embedded in the binary by `sqlx::migrate!`, as in development). Worker and web
  wait for the API's health check. No separate migrate job: one writer, one place, nothing to forget on upgrade.
- **Web runtime config by placeholder substitution.** `NEXT_PUBLIC_*` values are inlined into JavaScript at build time, and a
  container image is built once for every organisation. The image is built with placeholders for the OIDC authority and client id;
  `docker-entrypoint.sh` replaces them in `.next` when the container starts. The alternative (one image per customer, or a runtime
  `/config.js`) means rebuilding or changing application code. `/api` is proxied to `http://api:3000` by a Next rewrite, which is
  fixed at build time (build argument `ATLAS_API_URL`); it keeps the browser same-origin, so the API still needs no CORS.
- **Next standalone output**, enabled only by `ATLAS_STANDALONE=1` (the Dockerfile), so development and CI builds are unchanged.
- **Identity stays Keycloak**, in production mode with its own database in the same Postgres, and a production realm file
  (`atlas-realm.prod.json`: no dev users, no dev secret, no password grant, redirect URIs from `ATLAS_WEB_URL`). Compose substitutes
  secrets into it from `.env`. The realm is imported once; it is not re-applied on upgrade.
- **No default secrets.** `scripts/install.sh` generates every secret; Compose refuses to start if one is unset.
  Ports bind to 127.0.0.1 by default; TLS is the operator's reverse proxy.
- First organisation: `scripts/create-first-admin.sh` (Keycloak user plus SQL using `atlas_seed_standard_roles`), because tenants are
  created by an owner connection, not by the app role ([0001](0001-tenant-isolation-rls.md)). The guided in-app setup is [0037](0037-onboarding.md).

## Consequences and limits

- The public Keycloak URL must be reachable from the API container (the user provisioner derives its admin URL from the issuer).
- There is no release workflow (ADR 0034); the images were built and the stack started locally only.
- No Kubernetes or Helm chart yet.
