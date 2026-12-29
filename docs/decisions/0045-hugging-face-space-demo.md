# 0045: A one-container image for a Hugging Face Space, as a stopgap demo host

Status: accepted. Builds on ADR 0042 (demo mode) and 0043 (free hosting kit). Built: `deploy/hf-space/`, `scripts/make-space.sh`,
`docs/deploy/hugging-face-space.md`.

## Context

The primary free host (an Oracle Always Free VM) can be out of capacity for days, and a demo on the owner's laptop disappears when the laptop
sleeps. The owner wanted a host that stays out of the way when idle and starts again when someone visits. Hugging Face documents free "CPU Basic"
Spaces with 2 vCPU, 16 GB RAM and a free but non-persistent disk; a free Space sleeps after 48 hours without visitors and wakes on the next visit.
A Docker Space runs exactly one container, and Atlas normally runs five.

## Decision

- **One image with Postgres, the API, the worker and the web server** (`deploy/hf-space/Dockerfile`, `entrypoint.sh`). Caddy is left out: the
  platform ends HTTPS and the web server already forwards `/api` to the API. It reuses the API and web build steps of the existing Dockerfiles; no
  new dependency, no supervisor program (a Bash script stops everything if the API, worker or web server stops so the platform restarts it).
- **Everything is made at start**: Postgres is initialised, the signing key and secrets are generated, the shared demo organisation is seeded and swapped
  in with the same two steps as `scripts/demo-reset.sh`. Nothing is kept between restarts, so this host is for a demo and never for real data.
- **Demo mode on, no first administrator.** The shared demo organisation never expires and the sweep removes the visitors' own organisations; there is
  no permanent organisation to protect because there is no data worth keeping.
- **`scripts/make-space.sh` only assembles a folder.** Creating the Space and pushing to it are the owner's steps: a Space holds the source, so a public
  Space publishes the code, which is the owner's decision (repository visibility, `docs/operations/going-public.md`).

## Costs and what is not done

- Every restart runs the demo seed again (minutes), and visitors who arrive first see the site without "Try with demo data".
- A free Space can be changed or withdrawn by Hugging Face; the free-tier limits were read from its documentation and not verified on a real Space.
- `ATLAS_TRUST_PROXY=1` assumes one proxy in front; with more, the per-address limits could be wrong (too strict or bypassable).
- The image was built and run on the author's machine (arm64); the Space builds amd64 and the build limits there are untested.
- No data survives, no backups, one process tree: this is a stopgap, not a deployment of record.
