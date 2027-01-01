# Deploy Atlas for free

Four ways to run Atlas without paying, ranked from "nothing to install" to "a public server". Pick by what you want to do:

| # | Path | You get | Cost | Effort | Good for |
|---|---|---|---|---|---|
| 1 | **GitHub Codespaces** (try-out) | Atlas running in a browser tab, demo data loaded | GitHub's free monthly quota: its billing page (read 2026-12-25) lists 120 hours of compute and 15 GB-month of storage for a personal Free account and a per-machine-size multiplier, but does not say "core hours". Whether 120 means core-hours (about 30 hours on 4 cores) is **UNVERIFIED**: plan for that worst case | one click, then a first build of 30 minutes or more on 2 cores | looking around, no install |
| 2 | **Local quickstart** (`scripts/quickstart.sh`) | Atlas on your own computer at `http://localhost:8081`, demo data loaded | 0 | one command, Docker needed | trying it properly, developing, a private pilot |
| 3 | **Oracle Always Free VM** | A public HTTPS address anyone can open, with the demo mode | 0 if you follow [the walkthrough](oracle-always-free.md) and never upgrade | an hour, plus waiting | the public demo (the owner's goal) |
| 4 | **Your own machine + Cloudflare Tunnel** | A public HTTPS address from a machine you own | 0 plus electricity and a domain | needs a domain on Cloudflare | when Oracle has no capacity; see [free-hosting.md](free-hosting.md) |

Provider limits and what is free where: [free-hosting.md](free-hosting.md). Oracle details: [oracle-always-free.md](oracle-always-free.md).
Nothing on these pages creates an account or deploys anything for you. The design choices are in [ADR 0043](../decisions/0043-free-hosting-kit.md).

**What was and was not run** (so you know what to trust). On a Mac with Docker, 2026-12-25: `./scripts/quickstart.sh` for real (images built from the checkout, demo data loaded,
sign-in shown), `./scripts/install.sh --demo --admin ... --mem-gb 12` on top of it (operator organisation, then the demo seed and swap; Postgres came up with 1536 MB shared_buffers),
`./scripts/smoke.sh` through the web address (all PASS in demo mode, and without it when `--create` was given (without `--create` the organisation checks are skipped, because the test organisation would never expire), FAIL lines with the plain message when the demo is not seeded or the address is wrong or stopped),
`backup.sh` then `restore.sh`, `scripts/tests/install-demo.test.sh`, and the quickstart's busy-port and no-Docker failures. Everything marked "not run" has not been run anywhere.

## 1. GitHub Codespaces

[![Open in GitHub Codespaces](https://github.com/codespaces/badge.svg)](https://codespaces.new/vigneshmaradiya/atlas)

The badge works only while you can open the repository (a private repository is visible to you, to nobody else). The container
(`.devcontainer/`) installs Rust and Node, starts Postgres through Docker, builds and starts the API, the worker and the web app, and loads the
demo data in the background (`tail -f /tmp/atlas-seed.log`). Port 5173 opens in a browser tab; sign in as `alice@demo-co.test` with the password
`Demo-Atlas-2026`. A codespace counts against your quota while it runs, and its storage counts while it exists: **stop it and delete it from github.com/codespaces when you are done, and keep the spending limit at $0** (Settings > Billing and plans: with no payment method, GitHub says usage is blocked once the quota is used; with one, usage beyond the quota is billed up to your budget). Delete idle codespaces; do not leave one for days.
**Not run**: there is no Codespaces access here, so the container definition was checked for syntax only (JSON and `shellcheck`). Expect to fix a first-start
detail. The container asks for 2 cores / 8 GB, which makes the first Rust build slow (30 minutes or more) but uses the smallest share of the quota; the 32 GB storage request is above the 15 GB-month free storage figure only while the codespace exists, so delete it after use (**UNVERIFIED** how GitHub bills that).

## 2. Local quickstart

```sh
git clone https://github.com/vigneshmaradiya/atlas.git && cd atlas
./scripts/quickstart.sh            # add --dry-run first to see the checks and the plan
```

It checks that Docker runs, that the Compose plugin and `openssl` exist, and that port 8081 is free (each failure says what to do), then
runs `scripts/install.sh` (pulls the published images, or builds them from the checkout when none are published), loads twelve months
of demo data once and prints the address and the sign-in. Stop it with `docker compose -f deploy/docker-compose.yml down` (add `-v` to erase the data).
Needs about 4 GB of free memory while the images build; see [Install](../operations/install.md).

## 3. Oracle Always Free VM: the owner's ordered checklist

Do these in order. A box is yours to tick; each step names the page with the detail.

1. [ ] Decide: public repository or deploy key ([oracle-always-free.md](oracle-always-free.md#the-repository-is-private)). Making the repository public is a separate,
       deliberate step ([going-public.md](../operations/going-public.md)); nothing here does it for you.
2. [ ] Optional but recommended, before the VM: publish the images (section "Release images" below), so the VM pulls instead of compiling for 20 minutes.
3. [ ] Create the Oracle account (home region `ap-mumbai-1`), **never upgrade it**, and set the 1-unit budget alert.
4. [ ] Choose a DuckDNS name; it is Atlas's permanent public address.
5. [ ] Create the one VM with [`deploy/oracle-cloud-init.yaml`](../../deploy/oracle-cloud-init.yaml) pasted into the form (edit `DOMAIN=`).
6. [ ] Add the two ingress rules (80, 443); point the DuckDNS name at the VM's IP.
7. [ ] SSH in and run the `install.sh --demo --domain ... --admin ...` line from the walkthrough (your organisation first, then the demo seed).
8. [ ] From your laptop: `./scripts/smoke.sh https://<name>.duckdns.org`; fix any FAIL before telling anyone.
9. [ ] **Off-VM backups** (below) set up, and **one restore rehearsed**, before real people enter anything. Put `deploy/.env` in your password manager.
10. [ ] Add the monthly checklist (below) to your calendar.

### What demo mode does on this server

`install.sh --demo` writes to `deploy/.env`: `ATLAS_DEMO=1`, `ATLAS_SIGNUP=open`, `ATLAS_DEMO_DAYS=7` (organisations and visitor accounts are deleted after 7
days), and caps that suit one small server: 100 live organisations, 300 visitor accounts, 100 new organisations a day (the code's own defaults are higher). Visitors get
"Try with demo data" on the sign-in page (a shared organisation) or can create their own. `--trust-proxy 1` makes the per-address limits see the real
visitor behind Caddy. Details and every variable: [organisations.md](organisations.md#demo-mode).
Behind a **Cloudflare Tunnel** the number of proxies in front differs and Caddy may not pass the visitor's address on (**UNVERIFIED**, not tested): if every
visitor shares one address, only the hourly totals protect you, so keep `ATLAS_DEMO_MAX_STARTS_PER_HOUR` and `_MAX_SIGNUPS_PER_HOUR` low.

### Off-VM backups

The VM is the only copy of the data, and Oracle may reclaim it. `backup.sh` already runs nightly (cloud-init installs the cron line, 7 days kept in
`/var/backups/atlas`). **Copy them off the machine**, with `deploy/.env` (the dump is useless without its secrets). Two free options:

The backups and `deploy/.env` belong to root (the cloud-init script runs as root; the `ubuntu` user is not in the `docker` group, so every Docker command here needs `sudo`).
Give `ubuntu` a copy first, on the VM, then fetch it from your laptop (not run):

```sh
# On the VM:
sudo mkdir -p /home/ubuntu/offvm && sudo cp /var/backups/atlas/*.dump /opt/atlas/deploy/.env /home/ubuntu/offvm/ && sudo chown -R ubuntu:ubuntu /home/ubuntu/offvm && chmod 700 /home/ubuntu/offvm
# On your laptop:
scp -i ~/.ssh/oracle_atlas "ubuntu@<ip>:/home/ubuntu/offvm/*" ~/atlas-backups/ && chmod 600 ~/atlas-backups/.env ~/atlas-backups/*.dump
# Then on the VM remove the extra copy: rm -r /home/ubuntu/offvm
```

Or, to Cloudflare R2's free 10 GB, as root on the VM after `rclone config` once (not run): `sudo rclone copy /var/backups/atlas r2:atlas-backups --max-age 2d`.

Rehearse a restore on a **spare machine** (your laptop is fine): `./scripts/quickstart.sh`, then `./scripts/restore.sh <dump>` and sign in. (The demo reset
and backup scripts themselves are in [install.md](../operations/install.md#backup-and-restore-postgres).) Do it once now, not on the day you need it.

### Demo reset

The shared demo organisation is rebuilt every night at 03:00 so visitors' changes are undone (cloud-init installed the cron line in `/etc/cron.d/atlas`). By hand:

```sh
cd /opt/atlas && sudo ./scripts/demo-reset.sh --selfhost     # a few minutes; the old demo stays usable until the swap
```

### What to watch

- **Disk**: `df -h /` (keep under 70%); `sudo docker system df`; `sudo du -sh /var/backups/atlas`. Prune: `sudo docker image prune -f`.
- **Caps**: `curl -s https://<name>/api/signup/config` shows whether sign-up is open and the demo days. If visitors report "The demo is full right now", the caps are
  reached: wait for the hourly sweep, or `sudo docker compose -f /opt/atlas/deploy/docker-compose.yml exec api atlas-api demo drop <address>` for a specific organisation.
- **Logs**: `sudo docker compose -f /opt/atlas/deploy/docker-compose.yml logs --since 1h api worker | grep -i -E "error|warn"`; the worker logs `expired demo organisation dropped`
  for each cleanup and an error when one fails (it is retried the next hour). The cron output is in `/var/log/atlas-demo-reset.log` and `/var/log/atlas-backup.log`.
- **Health**: `./scripts/smoke.sh https://<name>` any time; a free uptime checker that polls `/api/health` can alert you (a service you choose, **not set up here**).

### Release images

`.github/workflows/release-images.yml` builds the API and web images for amd64 **and arm64** (what the Oracle VM needs) and pushes them to GHCR when you push a
tag like `v0.1.0`. Each architecture is built on its own native runner (`ubuntu-24.04` and `ubuntu-24.04-arm`, free for public repositories; the first attempt built arm64
under emulation and hit the 6 hour limit), with a per-image, per-architecture `gha` build cache. The per-arch images are pushed as `<version>-amd64` and `<version>-arm64`,
and a last job joins them into `<version>` and `latest` for `ghcr.io/<owner>/atlas-api` and `atlas-web`. Like the other workflow it runs only once the repository is public
(ADR 0016). **Not run**: no tag was pushed and no image published, so the timing (expected well under an hour, **UNVERIFIED**) and the cache are untested. After the first push,
open the package on GitHub > Packages and set its visibility to Public, or pulls need a login (**UNVERIFIED**: GitHub's default for a first-time package).

To retry without a new git tag: Actions > Release images > Run workflow, **from `main`**, with `tag` set to the version (for example `v0.1.0`). It refuses if `ghcr.io` already has that
version tag, unless you tick `force`; `latest` only moves if you tick it (a tag push always moves it). `scripts/release-images.sh` is the manual, local equivalent (slow for arm64
unless run on an arm machine). Until the images exist `install.sh` falls back to building on the VM, which is slow on 2 OCPU but works.

### Bring it down

- **Stop everything, keep the data**: `sudo docker compose -f /opt/atlas/deploy/docker-compose.yml stop` (start again with `up -d`).
- **Erase Atlas, keep the VM**: `sudo docker compose -f /opt/atlas/deploy/docker-compose.yml down -v` deletes the database and certificates. Take a backup first.
- **Stop all billing risk**: in the Oracle console terminate the instance, **tick "permanently delete the attached boot volume"**, release any reserved public IP you
  created, and check Billing > Cost Analysis reads 0. Delete the DuckDNS name if you will not reuse it.
- **Close the account**: Oracle's own account-closing steps (not described here; **UNVERIFIED**).

### Monthly zero-cost checklist (10 minutes)

- [ ] Oracle: Billing > Cost Analysis reads **0**; Compute shows **one** instance and Block Storage no extra volumes; no unattached public IP.
- [ ] The VM is running (not reclaimed): `./scripts/smoke.sh https://<name>` passes.
- [ ] Disk under 70%; `sudo docker image prune -f`.
- [ ] A backup from this week exists **off** the VM, and the `deploy/.env` copy is current.
- [ ] `sudo apt-get update && sudo apt-get -y upgrade`, then `cd /opt/atlas && sudo ./scripts/upgrade.sh` if a new Atlas release is out (read `CHANGELOG.md`).
- [ ] Demo caps and the logs look sane (above). Rotate nothing you do not have to: `ATLAS_WEB_URL` never changes.
- [ ] Re-read the Oracle limits page once a quarter: [oracle-always-free.md](oracle-always-free.md) lists what was checked and when.

## 4. Your own machine + Cloudflare Tunnel

Follow the fallback path in [free-hosting.md](free-hosting.md#fallback-path-a-machine-you-own-plus-cloudflare-tunnel), with the demo flags: `./scripts/install.sh --demo --trust-proxy 2
--admin "Your organisation" you@example.com` (keep it local: no `--domain`; the tunnel adds the HTTPS name). The `2` is a guess for tunnel plus Caddy and is
**not tested**; see the caveat under "What demo mode does". Needs a domain whose DNS is on Cloudflare.

## Not done here

No account was created, no cloud command run, no image pushed, no workflow run, no key created. The cloud-init script, the Codespaces container and the Oracle steps were written
from documentation and checked for syntax only.
