# Hosting Atlas publicly on a free tier

Prices and limits checked on **2026-12-11** from each provider's own page (source in the last column of the table). They change
without notice: re-check before you commit. Read the "what not to do" note at the end first.

## What Atlas needs

Six containers from `deploy/docker-compose.yml`: Postgres, Keycloak (a Java server, plan on about 1 GB of RAM for it alone), the Rust
API, the worker, the Next web server and Caddy. In practice **2 GB RAM and a persistent disk**. That decides the choice: the
"one small free container" tiers below cannot host Keycloak plus the API, and none of them is a place for a persistent disk
except a virtual machine.

## Recommendation

- **Primary: an Oracle Cloud Always Free Arm VM running the compose file.** 2 OCPU / 12 GB RAM and 200 GB disk are free,
  and it runs the whole stack unchanged, with automatic HTTPS from Caddy.
- **Fallback: any machine you already own (an office PC, a Raspberry Pi 4/5 with 4 GB+, a spare laptop) plus a Cloudflare Tunnel**
  for public HTTPS without opening router ports. Same compose file. The Tunnel service is described by Cloudflare as outbound-only
  connections from `cloudflared`; I could not confirm its price or domain requirements from that page, so check
  https://www.cloudflare.com/products/tunnel/ yourself (a domain you control, with its DNS on Cloudflare, is the usual requirement).

Split hosting (API on one free service, database on Neon/Supabase, web on Pages) is **not recommended**, see the table.

## Free tiers checked

| Provider | What is free (as stated by the provider) | Catches | Fits Atlas? | Source |
|---|---|---|---|---|
| Oracle Cloud Always Free | Arm A1: 2 OCPU + 12 GB total (one VM or two); 200 GB block+boot storage; 5 volume backups; 2 AMD micro VMs (1 GB, 1/8 OCPU); 10 TB/month outbound | Idle VMs can be reclaimed (7 days with CPU, network and, on A1, memory all under 20% at the 95th percentile). Arm capacity is often "out of capacity" in a region. Sign-up asks for a card for identity verification (from Oracle's free-tier FAQ; not re-verified on 2026-12-11, the marketing page returned 403). | **Yes (primary)** | docs.oracle.com Always Free Resources |
| Fly.io | $1 credit with no card; $5 monthly usage once a card is added; up to 3 Machines | "All organizations require a credit card on file" appears on the same page; usage beyond the credit is billed. Small shared Machines cannot hold Keycloak. | No | docs.fly.io/about/pricing |
| Render | Free web service 512 MB, 750 h/month; free Postgres 256 MB RAM / 1 GB | Web service spins down after 15 min idle (about 1 min to wake). **Free Postgres expires 30 days after creation** (14 days grace) and has **no backups**. | No | render.com/docs/free |
| Railway | Free plan: $5 credit/month, up to 1 vCPU / 0.5 GB per service, 3 services, **no custom domains**; no card | Services sleep after 5 to 10 min without outbound traffic. | No | railway.com/pricing |
| Koyeb | 1 free web service (512 MB, 0.1 vCPU, 2 GB SSD); 1 free Postgres (5 h active time, 1 GB) | Card required ("to prevent fraud and abuse", $29 hold). Sleep behaviour not stated on the page. | No | koyeb.com/docs/faqs/pricing |
| Neon (Postgres) | 1 GB per project, 100 CU-hours per project, no card | Suspends after 5 min idle (cannot be turned off); only 6 hours of history, no scheduled snapshots. | Database only | neon.com/pricing |
| Supabase (Postgres) | 500 MB per project, 2 active projects | **Pauses after 1 week of inactivity**; automatic backups not included. | Database only | supabase.com/pricing |
| Cloudflare Pages | Free: 500 builds/month, 20,000 files, 25 MiB per file | Serves static files. Atlas web is a Next server (it proxies `/api`), not a static export, so Pages is not a drop-in. | No | developers.cloudflare.com/pages/platform/limits |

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
4. **DNS (yours).** Two A records pointing at the VM's public IP: `atlas.example.com` and `id.atlas.example.com`.
   Wait until `dig +short atlas.example.com` shows the IP; Caddy cannot get certificates before that.
5. **Docker.** `ssh ubuntu@<ip>`, then `curl -fsSL https://get.docker.com | sh && sudo usermod -aG docker $USER`, log out and in.
6. **Atlas.** On the VM:
   ```sh
   sudo apt-get install -y git openssl
   git clone https://github.com/vigneshmaradiya/atlas.git && cd atlas
   ./scripts/install.sh --build --domain atlas.example.com --admin "Your Company" you@example.com
   ```
   `--build` compiles natively on arm64 (10 to 20 minutes the first time) and so works before any image is published. Once you have run
   `scripts/release-images.sh` (multi-arch) you can drop `--build` and the VM will pull instead.
7. **Backups (do this today).** `./scripts/backup.sh /home/ubuntu/backups`, a cron entry for it, and copy the files **and
   `deploy/.env`** off the VM (`scp`, or `rclone` to any free storage you own). Rehearse `./scripts/restore.sh` once.
8. **Keep it alive.** Idle reclamation applies to the A1 shape; a lightly used ERP can look idle. Oracle's own policy
   is the reference; a paid account upgrade (pay-as-you-go, still free within Always Free limits) removes the reclamation risk and is
   worth it for anything people depend on.

## Fallback path: a machine you own plus Cloudflare Tunnel

Needs a domain whose DNS you can move to Cloudflare, and a free Cloudflare account (yours).

1. On the machine: `./scripts/install.sh` (local mode, Atlas at http://localhost:8081, sign-in at http://localhost:8180).
2. In the Cloudflare Zero Trust dashboard create a tunnel, install `cloudflared` as it shows, and add two public hostnames:
   `atlas.example.com` to `http://localhost:8081` and `id.atlas.example.com` to `http://localhost:8180`.
3. Tell Atlas its public addresses: edit `deploy/.env` (`ATLAS_WEB_URL=https://atlas.example.com`,
   `ATLAS_KEYCLOAK_URL=https://id.atlas.example.com`), then `docker compose -f deploy/docker-compose.yml up -d`.
   Caution: the Keycloak realm is imported only on the first start, so on an install that has already started with the localhost
   URLs, add the new web URL to the `atlas-web` client's redirect URIs and web origins in the Keycloak console (realm atlas).
   Starting with the final URLs avoids this: edit `deploy/.env` before the first `up`.
4. Backups as above. The machine must stay on, and your home or office connection is the availability ceiling.

## Cost and risk

| Path | Money | Main risks |
|---|---|---|
| Oracle Always Free VM | 0 within limits (card verification at sign-up) | Reclaimed if idle; region out of capacity; the VM is yours to patch and back up; single machine, no failover |
| Own machine + Tunnel | 0 plus electricity and the domain (about the cost of a domain per year) | Power or line outage; you open a path from the internet to your office machine, so keep it patched |
| Split free tiers (Render, Fly, Koyeb, Railway + Neon/Supabase) | 0 on paper | Cold starts, expiring or pausing databases (Render 30 days, Supabase 1 week idle), no backups, no room for Keycloak, untested with Atlas |

## What not to put on a free tier

Real customer or financial data **without tested, off-machine backups**. Free tiers can reclaim, pause or expire resources with
little notice, and a ledger cannot be re-typed. A trial, a demo, a pilot with copies of data, yes. Month-end books for a real
company, only with the backup routine running and a restore you have rehearsed, and ideally on a paid plan. Atlas itself is not yet
declared ready for production business operations (README status note).

## Not done here

No account was created, nothing was deployed and no image was pushed. Oracle's marketing page and Cloudflare Tunnel's pricing were
not verifiable from the pages fetched; those lines are marked above.
