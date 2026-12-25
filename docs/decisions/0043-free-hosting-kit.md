# 0043: Free hosting kit (demo install, quickstart, Oracle zero-cost path)

Status: accepted. Builds on ADR 0023 (deployment), 0042 (demo mode) and 0016 (free local checks). Built: `scripts/install.sh --demo`,
`scripts/quickstart.sh`, `scripts/smoke.sh`, `deploy/oracle-cloud-init.yaml`, `.devcontainer/`, `.github/workflows/release-images.yml`.

## Context

The owner wants a public try-out of Atlas that can never cost money, and strangers who can run it locally in one command. Oracle Always Free is the
only free host that runs the whole stack; its limits and reclamation rules shape the choices below.

## Decision

- **Zero-bill means never upgrading** the Oracle account and staying at the limits Oracle's documentation states (2 OCPU / 12 GB Arm, 100 GB boot), not the
  larger figure on its marketing page. The cost is that an idle VM may be reclaimed; backups leave the VM and a rebuild takes about 30 minutes.
- **`install.sh --demo`** writes demo mode and conservative caps (100 organisations, 300 visitors, 100 sign-ups a day) into `deploy/.env`, and the deploy and
  production Compose files pass every `ATLAS_DEMO*`, `ATLAS_SIGNUP` and `ATLAS_TRUST_PROXY` value to **both** the API and the worker (the worker's sweep needs the shared address).
- **Order**: the operator's organisation first (made by `create-first-admin.sh`, so it never expires), then the demo reset. The cloud-init script therefore stops before
  `--admin`: it holds no secret and cannot show a one-time link.
- **The demo is seeded from a `node:22-alpine` container** on the stack's network (`ATLAS_SEED_NETWORK`), so a server needs only Docker. The image is pulled at run
  time, pinned to an exact version and digest (`ATLAS_SEED_IMAGE` overrides it); nothing is added to the product's dependencies.
- **The cloud-init script clones the default branch unless `REF` names a release tag** (documented in the script): pin a tag once releases exist. It refuses the placeholder domain before installing, because `install.sh` keeps the first address it is given (ADR 0021).
- **Hosted publishing only when public**: the GHCR workflow, like CI, is skipped while the repository is private (ADR 0016).
- Postgres memory is set from `--mem-gb` (shared_buffers RAM/8, effective_cache_size RAM/2); the defaults still suit a 1 GB server.

## Costs and what is not done

- The release workflow has no build cache (the arm64 build is emulated and slow; the job timeout is 6 hours). A native arm64 runner or a `gha` cache is future work.
- The cloud-init script, the Codespaces container and the GHCR workflow were written from documentation and have not run on their real platforms.
- Behind a Cloudflare Tunnel the right `ATLAS_TRUST_PROXY` is a guess; only the hourly totals are certain protection there.
- No uptime monitoring, no automatic off-VM backup: both are the owner's choice of service.
