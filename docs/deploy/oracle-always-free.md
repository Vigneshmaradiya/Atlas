# Atlas on Oracle Cloud Always Free: the zero-cost walkthrough

Goal: one Oracle Always Free Arm VM running Atlas, and **never a bill**. Region: `ap-mumbai-1` (your home region; it cannot be changed
later, and Arm capacity there varies). This page is the step list; the provider comparison is in [free-hosting.md](free-hosting.md) and
the ranking of all paths is in [deploy-for-free.md](deploy-for-free.md).

**Status of the claims.** Checked on **2026-12-25** against Oracle's own page
[Always Free Resources](https://docs.oracle.com/en-us/iaas/Content/FreeTier/freetier_topic-Always_Free_Resources.htm): marked
"(checked)". Everything else about Oracle here is **UNVERIFIED**: I could not confirm it from an Oracle page, so the console wins
over this text. Nothing on this page was run against a real Oracle account: no account was created and no VM was made.

## The limits, and why this page says 2 OCPU / 12 GB

- (checked) Arm A1: "All tenancies get the first 1,500 OCPU hours and 9,000 GB hours per month for free for VM instances using the
  `VM.Standard.A1.Flex` shape ... For Always Free tenancies, this is equivalent to 2 OCPUs and 12 GB of memory", as one instance or up to two
  of 1 OCPU.
- Oracle's marketing page has said **4 OCPU / 24 GB** (that is 3,000 OCPU hours and 18,000 GB hours). The documentation page above does
  not contain those numbers. The two disagree, so this walkthrough stays at the smaller, documented figure: **2 OCPU / 12 GB**. Atlas
  needs about 1 GB, so nothing is lost. If the console offers more as "Always Free-eligible", you still do not need it.
- (checked) 200 GB of block and boot volume storage in total, 5 volume backups, 10 TB outbound data per month.
- (checked) Idle reclamation: an instance is idle when, for 7 days, CPU (95th percentile) is under 20%, network is under 20% **and** (A1
  only) memory is under 20%.
- (checked) Upgrading to Pay As You Go: "Oracle doesn't charge for Always Free resources after you upgrade, and will only charge you for usage
  above the Always Free limits". Not upgrading is therefore the way to make exceeding the limits **impossible**, rather than merely
  unlikely. That Oracle then refuses to create paid resources, rather than billing them, is **UNVERIFIED** (stated by the console flow, not
  by the page above): the "Always Free-eligible" label is what to trust.

## The three rules that keep the bill at zero

1. **Stay on the free account. Never click "Upgrade" or "Pay As You Go".** The cost: an idle VM can be reclaimed (see "Keep it alive").
   During the 30-day trial credit the console shows paid shapes too: ignore them and pick only what is labelled **Always Free-eligible**.
2. **Create only these**: one `VM.Standard.A1.Flex` VM (2 OCPU, 12 GB), its boot volume (100 GB, inside the 200 GB pool), the one public IP
   attached to it, the default VCN with its subnet. **Do not create**: a load balancer, NAT gateway, extra block volumes, an unattached
   reserved IP, databases (Autonomous, MySQL), file storage, a second VM, paid boot-volume backup policies.
3. **Set an alarm.** Billing & Cost Management > Budgets > Create budget: monthly amount 1 (your currency), alert at 1% of actual spend,
   e-mail to you. A free-only tenancy should never trigger it; if it does, stop the VM and look. (Budgets being free is **UNVERIFIED**.)

## Step by step (you do these; nothing here can be done for you)

1. **Account.** Sign up at oracle.com/cloud/free, home region `ap-mumbai-1`. A card is usually asked for identity verification
   (**UNVERIFIED**; Oracle's marketing page refused automated reading). Do not upgrade afterwards.
2. **A free name.** At duckdns.org (sign in with an account you already have) make a name, for example `myatlas` giving
   `myatlas.duckdns.org`. You point it at the VM's IP in step 8. **Decide the name now**: it becomes Atlas's public address and the token
   issuer, which cannot change later without locking everyone out (ADR 0021).
3. **Public or private repository.** The VM must be able to download Atlas. See "The repository is private" below, and pick one before step 5.
4. **Create the VM.** Compute > Instances > Create instance. Name `atlas`. Image: Canonical Ubuntu 24.04 (aarch64). Shape: change shape >
   Ampere > `VM.Standard.A1.Flex`, **2 OCPU, 12 GB**, with the "Always Free-eligible" badge visible (if it is missing, stop). Networking:
   default VCN and public subnet, assign a public IPv4. SSH keys: paste **your** public key (on your laptop
   `ssh-keygen -t ed25519 -f ~/.ssh/oracle_atlas`, paste `oracle_atlas.pub`; never share the private file). Boot volume: 100 GB, leave
   encryption defaults, no paid backup policy.
5. **Cloud-init.** Same form, Advanced options > Management > "Cloud-init script": paste the whole of
   [`deploy/oracle-cloud-init.yaml`](../../deploy/oracle-cloud-init.yaml) after changing the `DOMAIN=` line to your DuckDNS name.
   It opens the host firewall, installs Docker, fetches Atlas to `/opt/atlas`, runs `install.sh --demo --domain <name> --mem-gb 12` and
   schedules backups and the nightly demo reset. It contains no secret. (Not run: see the status note.)
6. **Create.** If you see "Out of host capacity", try another availability domain or retry in an hour. Never switch to a bigger or paid shape.
7. **Open the ports in Oracle's network.** VCN > your subnet > Security List > add ingress rules: source `0.0.0.0/0`, TCP, destination
   port 80, and another for 443. (22 for SSH already exists.) The host-side firewall is handled by the cloud-init script.
8. **Point the name at the VM.** In DuckDNS set the name's IP to the VM's public IP. Wait until `dig +short myatlas.duckdns.org` shows it.
   Caddy gets the HTTPS certificate by itself once it does (it retries while the name does not resolve yet).
9. **Wait about 20 to 30 minutes** (the first build compiles on the VM unless images were published), then SSH in
   (`ssh -i ~/.ssh/oracle_atlas ubuntu@<ip>`) and read `sudo tail /var/log/atlas-bootstrap.log`. Docker commands on this VM need `sudo` (the `ubuntu` user is not in the docker group).
    **If the log says `DOMAIN is not set`** the script stopped before installing anything: edit `/usr/local/sbin/atlas-bootstrap.sh` (the `DOMAIN=` line) and run
    it again with `sudo /usr/local/sbin/atlas-bootstrap.sh`. **If you already installed with a wrong name**, Atlas keeps the first address (it is the token issuer, ADR 0021) and a
    re-run says `--domain ignored`. Only on a fresh install with no data and no users you care about, start over: `cd /opt/atlas && sudo docker compose -f deploy/docker-compose.yml down -v && sudo rm deploy/.env`,
    then run the `install.sh` line below. That erases the database; with data, restore from a backup instead.
10. **Make your own organisation, then the demo.** The order matters: your organisation first (it never expires and keeps the expiry sweep
    safe), then the shared demo:
    ```sh
    cd /opt/atlas && sudo ./scripts/install.sh --demo --domain myatlas.duckdns.org --admin "Your organisation" you@example.com
    ```
    It prints a one-time link (30 minutes): open it and choose your password. The demo seeds for a few minutes after that.
11. **Check it from outside**, on your laptop: `./scripts/smoke.sh https://myatlas.duckdns.org` (every line should say PASS).

## The repository is private

The VM clones `https://github.com/vigneshmaradiya/atlas.git`, which works without a login only when the repository is **public**
(making it public is your decision; [going-public.md](../operations/going-public.md) lists what to check first and is not something this page
runs). Until then, there are two ways:

- **Public path (simplest).** Once the repository is public, the cloud-init script works as written.
- **Deploy-key path (stays private).** A deploy key is a read-only SSH key for one repository. On the VM run `ssh-keygen -t ed25519 -f
  ~/.ssh/atlas_deploy -N ""`, add `~/.ssh/atlas_deploy.pub` in GitHub > repository > Settings > Deploy keys (leave "Allow write access" off),
  and clone with `GIT_SSH_COMMAND="ssh -i ~/.ssh/atlas_deploy" git clone git@github.com:vigneshmaradiya/atlas.git /opt/atlas`. Then
  run the `install.sh` line from step 10 (skip step 5's cloud-init, or leave its `git clone` to fail harmlessly and rerun by hand). The key is
  generated on the VM, so the private half never travels; do not put a private key in cloud-init (it is readable from the VM's metadata).
  Images still need a build on the VM, because private GHCR packages need a login (see [deploy-for-free.md](deploy-for-free.md), release images).

## Fit Atlas into the free resources

- The whole stack needs about 1 GB RAM idle; 12 GB is ample. `install.sh --mem-gb 12` sets Postgres `shared_buffers` 1536 MB,
  `effective_cache_size` 6144 MB, `work_mem` 16 MB; the compose file rotates every container's log (10 MB x 3 files) so logs cannot fill the disk.
- Disk: the demo plus the nightly reset stays small; check `df -h /` monthly. Prune old images after an upgrade: `sudo docker image prune -f`.
- Traffic: 10 TB a month outbound is free; the demo's caps keep it far below that.

## Keep it alive (without upgrading)

A quiet demo can look idle for 7 days and be reclaimed. Cheapest first: (a) accept it: with the backups off the VM and this page, a rebuild
is about 30 minutes; (b) the nightly reset and backups add a little load (not guaranteed to cross 20%); (c) upgrading removes reclamation but
puts a card on file and ends the "cannot be billed" guarantee: **not recommended for your goal**.

## Things that can still cost money: look once a month

Billing > Cost Analysis should read 0. Look for a boot volume above the pool, a second VM, an unattached reserved IP, outbound traffic far
above 10 TB, anything created in a region you did not choose. Delete what you did not mean to create. How to bring it all down:
[deploy-for-free.md](deploy-for-free.md#bring-it-down).
