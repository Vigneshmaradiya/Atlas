# Hosting Atlas publicly on a free tier

> **Doing it?** The ranked paths and the ordered checklist are in [deploy-for-free.md](deploy-for-free.md); the zero-cost Oracle steps
> (including a cloud-init script) are in [oracle-always-free.md](oracle-always-free.md). This page stays the provider reference.

Prices and limits first checked on **2026-12-11** and re-checked on **2026-12-22** from each provider's own pages (source in the
last column of the table). Anything I could not confirm from a provider page is marked **UNVERIFIED**. Limits change without
notice: re-check before you commit. Read the "what not to do" note at the end first.

## Verdict in one paragraph

Free with no expiry, in practice: **Oracle Always Free A1** (whole app), **your own hardware plus Cloudflare Tunnel** (whole app),
**Cloudflare Pages/Workers static** and **GitHub Pages** (docs or landing only), and **Cloudflare R2 10 GB** (backup target).
Everything else is a trial, a sleeper, or too small. Real data needs tested, off-machine backups either way: rehearse
[`scripts/restore.sh`](../../scripts/restore.sh) before you trust any of this.

## What Atlas needs

Five containers from `deploy/docker-compose.yml`: Postgres, the Rust API, the worker, the Next web server and Caddy. In practice
**1 GB RAM and a persistent disk**. That decides the choice: the "one small free container" tiers below cannot host Postgres plus
the API, and none of them is a place for a persistent disk except a virtual machine.

## Recommendation

- **Primary: an Oracle Cloud Always Free Arm VM running the compose file.** 2 OCPU / 12 GB RAM and 200 GB disk are free,
  and it runs the whole stack unchanged, with automatic HTTPS from Caddy.
- **Fallback: any machine you already own (an office PC, a Raspberry Pi 4/5 with 4 GB+, a spare laptop) plus a Cloudflare Tunnel**
  for public HTTPS without opening router ports. Same compose file. The Tunnel service is described by Cloudflare as outbound-only
  connections from `cloudflared`. A **named tunnel needs a domain whose DNS is on Cloudflare**. The Zero Trust Free plan is $0 up to
  50 users and lists an "app connector (tunnels)" (inference: the pricing page does not use the word "Tunnel"). Quick tunnels
  (`trycloudflare.com`) need no domain but give a random hostname with no uptime guarantee and are documented as "for testing":
  do not use one for a public ERP.

Split hosting (API on one free service, database on Neon/Supabase, web on Pages) is **not recommended**, see the table. The one
split that is reasonable is static web on Cloudflare Pages with the API and database on your own VM, see
[Split: static web on Cloudflare Pages](#split-static-web-on-cloudflare-pages--apidb-elsewhere).

## Free tiers checked

| Provider | What is free (as stated by the provider) | Catches | Fits Atlas? | Source |
|---|---|---|---|---|
| Oracle Cloud Always Free | Arm A1: 2 OCPU + 12 GB total (one VM or two) (re-checked 2026-12-25 on docs.oracle.com: 1,500 OCPU hours and 9,000 GB hours a month; Oracle's marketing page has said 4 OCPU / 24 GB, which the documentation does not state, so Atlas plans for 2 / 12); 200 GB block+boot storage; 5 volume backups; 2 AMD micro VMs (1 GB, 1/8 OCPU); 10 TB/month outbound | Idle VMs can be reclaimed (7 days with CPU, network and, on A1, memory all under 20% at the 95th percentile). "Out of host capacity" is common for Arm in a region. Sign-up asks for a card for identity verification (**UNVERIFIED**: from Oracle's free-tier FAQ, the marketing page returned 403). Upgrading to pay-as-you-go stays $0 within the free limits and avoids reclamation, but puts you where usage above the limits is billed (the owner's zero-bill plan does not upgrade). | **Yes (primary)** | docs.oracle.com Always Free Resources |
| Fly.io | $1 credit with no card; $5 monthly usage once a card is added; up to 3 Machines | "All organizations require a credit card on file" appears on the same page; usage beyond the credit is billed. Small shared Machines are too small for the whole stack. | No | docs.fly.io/about/pricing |
| Render | Free web service 512 MB, 750 h/month; free Postgres 256 MB RAM / 1 GB | Web service spins down after 15 min idle (about 1 min to wake). **Free Postgres expires 30 days after creation** (14 days grace) and has **no backups**. | No | render.com/docs/free |
| Railway | Free plan: $5 credit/month, up to 1 vCPU / 0.5 GB per service, 3 services, **no custom domains**; no card | Services sleep after 5 to 10 min without outbound traffic. | No | railway.com/pricing |
| Koyeb | 1 free web service (512 MB, 0.1 vCPU, 2 GB SSD); 1 free Postgres (5 h active time, 1 GB) | Card required ("to prevent fraud and abuse", $29 hold). Sleep behaviour not stated on the page. | No | koyeb.com/docs/faqs/pricing |
| Neon (Postgres) | 1 GB per project, 100 CU-hours per project, no card | Suspends after 5 min idle (cannot be turned off); only 6 hours of history, no scheduled snapshots. | Database only | neon.com/pricing |
| Supabase (Postgres) | 500 MB per project, 2 active projects | **Pauses after 1 week of inactivity**; automatic backups not included. | Database only | supabase.com/pricing |
| Google Cloud e2-micro | One VM in us-west1, us-central1 or us-east1; 30 GB disk; 1 GB egress/month | Billing account required. "No end date", but Google may change it with 30 days' notice. **1 GB RAM is too small** for Postgres + Rust API + web (CPU spec **UNVERIFIED**). | No | docs.cloud.google.com/free/docs/free-cloud-features |
| AWS free plan | Account closes after 6 months or when credits run out ($100, up to $200 total) | A trial, not a standing free tier. | Trial only | aws.amazon.com/free |
| Azure free account | 12 months of free monthly amounts for some services (new customers); 65+ other services stay free within monthly limits | A trial for the main services, not a standing free VM. | Trial only | azure.microsoft.com/en-us/pricing/free-services |
| Cloudflare Containers | No free tier: needs Workers Paid ($5/month); basic instance 1 GiB, 1/4 vCPU | Too small and not free. | No | developers.cloudflare.com/containers/pricing |
| Cloudflare Workers Free | 100k requests/day, 10 ms CPU, 128 MB | Cannot host Postgres or the Rust API. Pages Functions count against this quota. | No | developers.cloudflare.com/workers/platform/limits |
| Cloudflare D1 / Hyperdrive | D1 is SQLite | Atlas needs Postgres RLS, roles, `NUMERIC` and its migrations: none of that runs on SQLite. Hyperdrive is a connection pool in front of a Postgres you host elsewhere, not a database. | No | not re-opened |
| Cloudflare Pages | Free: 500 builds/month, 20,000 files, 25 MiB per file, 100 custom domains per project | Serves static files only. The web tier can be exported for it (see cloudflare-pages.md) but the API and database still need a host, and Functions share Workers' 100,000 requests/day. | Web tier only | developers.cloudflare.com/pages/platform/limits |
| Cloudflare R2 | Free: 10 GB-month, 1M class A and 10M class B operations, no egress fees | Card requirement **UNVERIFIED**. A good off-machine backup target: `rclone` the output of `scripts/backup.sh`. | Backups only | developers.cloudflare.com/r2/pricing |
| GitHub Pages | 1 GB site, 100 GB/month soft bandwidth cap | Terms say not for commercial SaaS or sensitive data. | Docs and landing only, never the app | docs.github.com/en/pages/getting-started-with-github-pages/github-pages-limits |

Neon and Supabase are PostgreSQL, but Atlas relies on row level security and the app/owner role split from its migrations; I have
not tested either, so treat them as unsupported.

## Primary path: Oracle Always Free VM

What only you can do: create the Oracle account (identity, card verification), pick the home region (it cannot be changed), register
a domain and create its DNS records, and own the backups. None of this can be done on your behalf.

1. **Account.** Sign up at https://www.oracle.com/cloud/free/ . Choose the home region carefully; Arm capacity varies by region.
2. **VM.** Compute > Instances > Create: image Ubuntu 24.04 (aarch64), shape `VM.Standard.A1.Flex` with 2 OCPU / 12 GB, boot volume
   100 GB, add your SSH public key, assign a public IPv4. If you get "Out of capacity", retry later or in another availability domain.
3. **Open ports.** In the VM's subnet Security List add ingress rules for TCP 80 and 443 from 0.0.0.0/0. On the Ubuntu image also open
   the host firewall (these images ship restrictive iptables rules; check with `sudo iptables -L INPUT -n --line-numbers`):
   ```sh
   sudo iptables -I INPUT 5 -p tcp --dport 80 -j ACCEPT
   sudo iptables -I INPUT 5 -p tcp --dport 443 -j ACCEPT
   sudo apt-get install -y iptables-persistent && sudo netfilter-persistent save
   ```
4. **DNS (yours).** One A record pointing at the VM's public IP: `atlas.example.com`.
   Wait until `dig +short atlas.example.com` shows the IP; Caddy cannot get certificates before that.
5. **Docker.** `ssh ubuntu@<ip>`, then `curl -fsSL https://get.docker.com | sh && sudo usermod -aG docker $USER`, log out and in.
6. **Atlas.** On the VM:
   ```sh
   sudo apt-get install -y git openssl
   git clone https://github.com/vigneshmaradiya/atlas.git && cd atlas
   ./scripts/install.sh --build --domain atlas.example.com --admin "Your Company" you@example.com
   ```
   `--build` compiles natively on arm64 (10 to 20 minutes the first time) and so works before any image is published. Once the release workflow
   (`.github/workflows/release-images.yml`) or `scripts/release-images.sh` (multi-arch) has published images you can drop `--build` and the VM will pull instead.
   For a public try-out add `--demo` (see [deploy-for-free.md](deploy-for-free.md#what-demo-mode-does-on-this-server)); check the result with `./scripts/smoke.sh https://atlas.example.com`.
7. **Backups (do this today).** `./scripts/backup.sh /home/ubuntu/backups`, a cron entry for it, and copy the files **and
   `deploy/.env`** off the VM (`scp`, or `rclone` to any free storage you own, for example Cloudflare R2's 10 GB free tier). Rehearse `./scripts/restore.sh` once.
8. **Keep it alive.** Idle reclamation applies to the A1 shape; a lightly used ERP can look idle. Oracle's own policy
   is the reference. A paid upgrade removes the reclamation risk but ends the "cannot be billed" guarantee: choose deliberately
   ([oracle-always-free.md](oracle-always-free.md#keep-it-alive-without-upgrading)). With `install.sh --demo` and the cloud-init script the steps
   above collapse into [the walkthrough](oracle-always-free.md); this list stays as the manual route.

## Fallback path: a machine you own plus Cloudflare Tunnel

Needs a domain whose DNS you can move to Cloudflare, and a free Cloudflare account (yours).

1. On the machine: `./scripts/install.sh` (local mode, Atlas at http://localhost:8081).
2. In the Cloudflare Zero Trust dashboard create a tunnel, install `cloudflared` as it shows, and add a public hostname:
   `atlas.example.com` to `http://localhost:8081`.
3. Tell Atlas its public addresses: edit `deploy/.env` (`ATLAS_WEB_URL=https://atlas.example.com`),
   then `docker compose -f deploy/docker-compose.yml up -d`. Caution: this address is the token issuer and the owner of every
   account (ADR 0021), so set it before the first `up` and before creating the first administrator; changing it later locks
   everyone out.
4. Backups as above. The machine must stay on, and your home or office connection is the availability ceiling.

## Split: static web on Cloudflare Pages + API/DB elsewhere

Setup steps are in [cloudflare-pages.md](cloudflare-pages.md). Summary of the trade:

- For a demo, the all-in-one compose file on Oracle (above) is simpler and less risky.
- A split puts the web and the API on different origins. That moves the cookie and token-issuer risk to you: the address Atlas
  uses as issuer and cookie owner must match what browsers actually visit.
- Set `ATLAS_WEB_URL` before the first administrator exists (ADR 0021). Changing it later locks everyone out.
- Pages Functions count against the Workers Free quota above, and the database still needs a host (Oracle VM or your own machine).

## Cost and risk

| Path | Money | Main risks |
|---|---|---|
| Oracle Always Free VM | 0 within limits (card verification at sign-up) | Reclaimed if idle; region out of capacity; the VM is yours to patch and back up; single machine, no failover |
| Own machine + Tunnel | 0 plus electricity and the domain (about the cost of a domain per year) | Power or line outage; you open a path from the internet to your office machine, so keep it patched |
| Split free tiers (Render, Fly, Koyeb, Railway + Neon/Supabase) | 0 on paper | Cold starts, expiring or pausing databases (Render 30 days, Supabase 1 week idle), no backups, no room for the stack, untested with Atlas |

## What not to put on a free tier

Real customer or financial data **without tested, off-machine backups**. Free tiers can reclaim, pause or expire resources with
little notice, and a ledger cannot be re-typed. A trial, a demo, a pilot with copies of data, yes. Month-end books for a real
company, only with the backup routine running and a restore you have rehearsed, and ideally on a paid plan. Atlas itself is not yet
declared ready for production business operations (README status note).

## Not done here

No account was created, nothing was deployed and no image was pushed. Items marked **UNVERIFIED** (Oracle card at sign-up, R2 card
requirement, e2-micro CPU spec, "Tunnel" naming on the Zero Trust pricing page) could not be confirmed from provider pages.
