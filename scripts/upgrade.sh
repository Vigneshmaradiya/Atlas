#!/bin/sh
# Upgrades a self-host install (deploy/docker-compose.yml) to a newer Atlas version: `atlas upgrade` (ADR 0027).
#   ./scripts/upgrade.sh                    upgrade to the newest image (tag "latest"), asking before it starts
#   ./scripts/upgrade.sh --check            show current and available version and pending migrations; changes nothing
#   ./scripts/upgrade.sh --to v0.2.0        a specific image tag      --yes  do not ask      --dry-run  only print the plan
#   ./scripts/upgrade.sh --rollback         go back to before the last upgrade: restores its backup and previous images
#   ./scripts/upgrade.sh --rollback --images-only   keep today's data, only start the previous images (safe after a failed upgrade)
# Other options: --no-pull (use images already on this machine, e.g. built with install.sh --build), --timeout SECONDS (180),
#   --backup-dir DIR (./backups), --prune (after success, delete all but the 5 newest backups), --no-backup --i-have-a-backup
#   (skip the safety backup: you own the consequences).
# --check downloads the new images (it moves a local tag such as "latest"); it changes nothing else.
# Exit codes: 0 done (or --check: up to date) | 1 stopped before changing anything | 2 bad usage | 3 failed while migrating
#   | 4 failed after migrating (see the message for the database state) | 5 you declined | 10 --check: an upgrade is available
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
DEPLOY=$ROOT/deploy
ENVF=$DEPLOY/.env
STATEF=$DEPLOY/.upgrade-state
TO=latest CHECK=0 YES=0 DRY=0 NOBACKUP=0 HAVEBACKUP=0 NOPULL=0 PRUNE=0 ROLLBACK=0 IMAGES_ONLY=0 TIMEOUT=180
BACKUPS=${ATLAS_BACKUP_DIR:-$ROOT/backups}
need() { [ $# -ge 2 ] || { echo "$1 needs a value (see --help)" >&2; exit 2; }; }
while [ $# -gt 0 ]; do
  case $1 in
    --check) CHECK=1 ;; --yes|-y) YES=1 ;; --dry-run) DRY=1 ;; --no-pull) NOPULL=1 ;; --prune) PRUNE=1 ;;
    --no-backup) NOBACKUP=1 ;; --i-have-a-backup) HAVEBACKUP=1 ;; --rollback) ROLLBACK=1 ;; --images-only) IMAGES_ONLY=1 ;;
    --to) need "$@"; TO=$2; shift ;; --timeout) need "$@"; TIMEOUT=$2; shift ;; --backup-dir) need "$@"; BACKUPS=$2; shift ;;
    -h|--help) sed -n '2,13p' "$0"; exit 0 ;;
    *) echo "unknown option: $1 (see --help)" >&2; exit 2 ;;
  esac
  shift
done
case $TO in ''|*[!a-zA-Z0-9._-]*) echo "--to must be an image tag like v0.2.0" >&2; exit 2 ;; esac
case $TIMEOUT in ''|*[!0-9]*) echo "--timeout must be a number of seconds" >&2; exit 2 ;; esac
if [ $NOBACKUP = 1 ] && [ $HAVEBACKUP = 0 ]; then
  echo "--no-backup is refused unless you also pass --i-have-a-backup: migrations cannot be reversed, a backup is the only way back." >&2; exit 2
fi
[ -f "$ENVF" ] || { echo "deploy/.env not found: this script upgrades an install made by scripts/install.sh." >&2; exit 1; }

say() { printf '%s\n' "$*"; }
die() { code=$1; shift; printf '\n%s\n' "$*" >&2; exit "$code"; }
step() { printf '\n== %s\n' "$*"; }
plan() { say "[dry-run] $*"; }
compose() { docker compose -f "$DEPLOY/docker-compose.yml" "$@"; }
envget() { grep "^$1=" "$ENVF" | tail -1 | cut -d= -f2-; }
jget() { sed -n "s/.*\"$1\":\"\{0,1\}\([^\",}]*\).*/\1/p" | head -1; }
api_get() { compose exec -T api curl -fsS --max-time 5 "http://localhost:3000$1"; }
confirm() { # confirm "question" word
  [ $YES = 1 ] && return 0
  printf '%s Type %s to continue: ' "$1" "$2"; read -r a || a=""
  [ "$a" = "$2" ] || { say "Cancelled. Nothing was changed."; exit 5; }
}

REPO=$(envget ATLAS_IMAGE_REPO); REPO=${REPO:-ghcr.io/vigneshmaradiya/atlas}
CUR_TAG=$(envget ATLAS_VERSION); CUR_TAG=${CUR_TAG:-latest}
STAMP=$(date +%Y%m%d-%H%M%S)
command -v docker >/dev/null 2>&1 && docker info >/dev/null 2>&1 || die 1 "Docker is not available (is it running, and may you use it?)."
state() { # state KEY=VALUE ... : rewrite the state file with what a rollback needs
  { for kv in "$@"; do printf "%s='%s'\n" "${kv%%=*}" "${kv#*=}"; done; } > "$STATEF.tmp" && mv "$STATEF.tmp" "$STATEF"
}

# ---------------------------------------------------------------- rollback
rollback_images() { # start the images saved before the upgrade, keeping the database as it is
  say "Starting the previous images ($1) against the current database..."
  for s in api worker web; do
    ATLAS_VERSION=$1 ATLAS_AUTO_MIGRATE=false compose up -d --no-deps --wait --wait-timeout 180 "$s" || return 1
  done
}
if [ $ROLLBACK = 1 ]; then
  [ -f "$STATEF" ] || die 1 "No $STATEF: there is no recorded upgrade to roll back."
  # shellcheck disable=SC1090
  . "$STATEF"
  [ -n "${FROM_TAG:-}" ] || die 1 "$STATEF is incomplete (no previous image recorded)."
  docker image inspect "$REPO-api:$FROM_TAG" >/dev/null 2>&1 || die 1 "The saved previous image $REPO-api:$FROM_TAG is no longer on this machine."
  if [ $IMAGES_ONLY = 1 ]; then
    [ "${SCHEMA_ADVANCED:-0}" = 0 ] || die 1 "That upgrade applied migrations. The previous version refuses to start on a database newer than itself (by design), so only a full restore can take you back:  ./scripts/upgrade.sh --rollback"
    say "Rolling back to the previous images ($FROM_TAG, was $FROM_VERSION). The database is not touched; that upgrade applied no migrations."
    [ $DRY = 1 ] && { plan "start images $FROM_TAG for api, worker, web"; exit 0; }
    confirm "This replaces the running Atlas containers." yes
    rollback_images "$FROM_TAG" || die 4 "The previous images did not become healthy: see docker compose logs."
  else
    [ -s "${BACKUP:-}" ] || die 1 "The backup recorded for that upgrade (${BACKUP:-none}) is missing or empty."
    say "Rollback = restore the backup taken before the upgrade, then start the previous images ($FROM_TAG, was $FROM_VERSION)."
    say "Backup: $BACKUP"
    say "EVERYTHING entered into Atlas after that backup (started $STARTED) will be lost."
    [ $DRY = 1 ] && { plan "restore $BACKUP, then start images $FROM_TAG"; exit 0; }
    confirm "This DELETES the current database." restore
    echo atlas | ATLAS_VERSION=$FROM_TAG ATLAS_AUTO_MIGRATE=false "$ROOT/scripts/restore.sh" "$BACKUP" || die 4 "The restore failed. Your backup is intact at $BACKUP; see docs/operations/runbook.md."
  fi
  sed "s|^ATLAS_VERSION=.*|ATLAS_VERSION=$FROM_TAG|" "$ENVF" > "$ENVF.tmp" && cat "$ENVF.tmp" > "$ENVF" && rm -f "$ENVF.tmp"
  state "PHASE=rolled-back" "FROM_TAG=$FROM_TAG" "FROM_VERSION=$FROM_VERSION" "BACKUP=$BACKUP" "STARTED=$STARTED"
  say "Rolled back. deploy/.env now pins ATLAS_VERSION=$FROM_TAG (a local image); set it again when you upgrade."
  exit 0
fi

# ---------------------------------------------------------------- preflight (read-only)
step "Checking the install"
running=$(compose ps --status running --services 2>/dev/null || true)
for s in postgres api web; do
  printf '%s\n' "$running" | grep -qx "$s" || die 1 "The $s service is not running. Start Atlas first (docker compose -f deploy/docker-compose.yml up -d), then upgrade."
done
compose exec -T postgres pg_isready -U atlas -d atlas >/dev/null 2>&1 || die 1 "Postgres does not accept connections."
if CUR=$(api_get /version 2>/dev/null); then
  CUR_VERSION=$(printf '%s' "$CUR" | jget version); CUR_SCHEMA=$(printf '%s' "$CUR" | jget schema_version); CUR_SHA=$(printf '%s' "$CUR" | jget git_sha | sed "s/^null$//")
  api_get /readyz >/dev/null 2>&1 || die 1 "The running Atlas is not ready (/readyz fails). Fix that first; upgrading a sick system hides the cause."
else
  # A build from before versions existed: take the schema from the database, readiness from the old /health.
  CUR_VERSION="unknown (older build)"; CUR_SHA=""
  CUR_SCHEMA=$(compose exec -T postgres psql -U atlas -d atlas -Atc "SELECT max(version) FROM _sqlx_migrations WHERE success" | tr -d '\r')
  api_get /health >/dev/null 2>&1 || die 1 "The running API does not answer /version or /health: it is not healthy. Fix that first."
fi
DBSIZE=$(compose exec -T postgres psql -U atlas -d atlas -Atc "SELECT pg_database_size('atlas')" | tr -d '\r')
FREE_KB=$(df -Pk "$ROOT" | awk 'NR==2{print $4}')
NEED_KB=$(( DBSIZE / 1024 * 2 ))
[ "$FREE_KB" -ge "$NEED_KB" ] || die 1 "Not enough free disk: $((FREE_KB / 1024)) MB free, need twice the database ($((NEED_KB / 1024)) MB) for the backup and its check."
say "Running: Atlas $CUR_VERSION${CUR_SHA:+ ($CUR_SHA)}, schema $CUR_SCHEMA, image tag $CUR_TAG. Database $((DBSIZE / 1048576)) MB, $((FREE_KB / 1024)) MB free. All services up and ready."

# ---------------------------------------------------------------- the new version
export_target() { ATLAS_VERSION=$TO; export ATLAS_VERSION; }
if [ $DRY = 1 ]; then
  plan "pull $REPO-api:$TO and $REPO-web:$TO (skipped: not downloading in a dry run), then read the new version and pending migrations from the new image"
else
  export_target
  if [ $NOPULL = 0 ]; then
    step "Pulling $TO"
    compose pull api web || die 1 "Could not pull the images for tag $TO. Nothing was changed. (Built locally? use --no-pull)"
  fi
  docker image inspect "$REPO-api:$TO" >/dev/null 2>&1 || die 1 "Image $REPO-api:$TO is not on this machine (use it without --no-pull, or build it)."
  NEW=$(compose run --rm --no-deps -T api atlas-api version 2>&1 || true)
  printf '%s' "$NEW" | grep -q '"latest_migration"' || die 1 "The new image does not answer \`atlas-api version\` (not an Atlas image, or too old to upgrade with this script): $NEW"
  NEW=$(printf '%s\n' "$NEW" | grep '"latest_migration"' | tail -1)
  NEW_VERSION=$(printf '%s' "$NEW" | jget version); NEW_SCHEMA=$(printf '%s' "$NEW" | jget latest_migration); NEW_SHA=$(printf '%s' "$NEW" | jget git_sha | sed "s/^null$//")
  NEW_MIN=$(printf '%s' "$NEW" | jget min_schema_supported)
  PENDING=$(compose run --rm --no-deps -T -e ATLAS_AUTO_MIGRATE=false api atlas-api migrate --dry-run 2>&1) || die 1 "The new version refuses this database:
$PENDING"
  printf '%s\n' "$PENDING" | grep '^pending ' | sed 's/^/  /' || true
  NPEND=$(printf '%s\n' "$PENDING" | grep -c '^pending ' || true)
  say "Available: Atlas $NEW_VERSION${NEW_SHA:+ ($NEW_SHA)} (tag $TO), schema $NEW_SCHEMA; $NPEND migration(s) pending."
  if [ "$NEW_MIN" -gt "$CUR_SCHEMA" ] 2>/dev/null; then
    die 1 "This release can only upgrade from schema $NEW_MIN or newer; you are at $CUR_SCHEMA. Upgrade to an intermediate release first (see the changelog)."
  fi
  if [ $CHECK = 1 ]; then
    if [ "$NPEND" = 0 ] && [ "$NEW_VERSION" = "$CUR_VERSION" ] && [ "$NEW_SHA" = "$CUR_SHA" ]; then say "Up to date."; exit 0; fi
    say "An upgrade is available: run ./scripts/upgrade.sh${TO:+ --to $TO}"; exit 10
  fi
fi
if [ $DRY = 0 ] && [ "$NPEND" = 0 ] && [ "$NEW_VERSION" = "$CUR_VERSION" ] && [ "$NEW_SHA" = "$CUR_SHA" ] && [ "$TO" = "$CUR_TAG" ]; then
  say "Already running this version with nothing to migrate: nothing to do."; exit 0
fi
[ $CHECK = 1 ] && { say "--check with --dry-run does not download; run --check alone."; exit 0; }

# ---------------------------------------------------------------- plan and confirmation
step "Plan"
say " 1. back up the database to $BACKUPS and verify the backup$( [ $NOBACKUP = 1 ] && printf ' (SKIPPED by your request)')"
say " 2. keep the current images as $REPO-api:pre-upgrade-$STAMP (rollback)"
say " 3. apply the new migrations with the new image (the old version keeps serving meanwhile)"
say " 4. replace api, then worker, then web, one at a time; the proxy keeps running"
say "    With one api container expect a few seconds in which requests fail while it restarts."
say " 5. wait up to ${TIMEOUT}s for /readyz and /version to report the new version, then smoke-test the web proxy"
say " If anything fails after step 3 starts, nothing is undone silently: you will be told the database state and the way back."
[ $DRY = 1 ] && { plan "stopping here: no change was made"; exit 0; }
confirm "Upgrade Atlas $CUR_VERSION -> $NEW_VERSION?" yes

# ---------------------------------------------------------------- 1. backup
STARTED=$(date '+%Y-%m-%d %H:%M:%S'); T0=$(date +%s); BACKUP=""
if [ $NOBACKUP = 1 ]; then
  say "Skipping the backup (--no-backup --i-have-a-backup)."
else
  step "Backing up"
  out=$("$ROOT/scripts/backup.sh" "$BACKUPS") || die 1 "The backup failed, so nothing was changed."
  BACKUP=${out##*wrote }
  [ -s "$BACKUP" ] || die 1 "The backup file is missing or empty ($BACKUP): nothing was changed."
  compose exec -T postgres pg_restore --list < "$BACKUP" >/dev/null 2>&1 || die 1 "The backup does not read back (pg_restore --list failed): nothing was changed. Keep $BACKUP for inspection."
  say "Backup verified: $BACKUP ($(wc -c < "$BACKUP" | tr -d ' ') bytes, readable by pg_restore)."
fi

# ---------------------------------------------------------------- 2. remember what runs now
FROM_TAG=pre-upgrade-$STAMP
for svc in api web; do
  id=$(docker inspect --format '{{.Image}}' "$(compose ps -q $svc | head -1)")
  docker tag "$id" "$REPO-$svc:$FROM_TAG"
done
# SCHEMA_ADVANCED: this upgrade has applied (or may have applied) migrations, so the previous version can no longer start on the database.
ADV=0; [ "$NPEND" = 0 ] || ADV=1
save() { state "PHASE=$1" "FROM_TAG=$FROM_TAG" "FROM_VERSION=$CUR_VERSION" "FROM_ENV_TAG=$CUR_TAG" "TO_TAG=$TO" "BACKUP=$BACKUP" "STARTED=$STARTED" "SCHEMA_ADVANCED=$ADV"; }
save backed-up

# ---------------------------------------------------------------- 3. migrate
step "Migrating the database"
save migrating
if ! compose run --rm --no-deps -T -e ATLAS_AUTO_MIGRATE=false api atlas-api migrate; then
  save migrate-failed
  die 3 "THE MIGRATION FAILED.
State of the database: each migration runs in its own transaction, so the one that failed left nothing behind. Migrations that finished
before it stay applied (schema may be ahead of $CUR_SCHEMA by those). They only add things, so the version that is running now ($CUR_VERSION)
keeps serving, as long as it is not restarted: a restarted old version refuses a database that is ahead of it. No service was replaced.
Your options: fix the cause (the message above) and run this script again; or, to discard everything since the backup,
  ./scripts/upgrade.sh --rollback        (restores ${BACKUP:-<no backup was taken>}; entries made since $STARTED are lost)"
fi
# Ledger hash chains (ADR 0028): chain existing history now, not inside the first user request after the upgrade. Idempotent;
# when it fails the first audited write chains it instead, so this only warns.
compose run --rm --no-deps -T -e ATLAS_AUTO_MIGRATE=false api atlas-api audit backfill \
  || say "Warning: 'atlas-api audit backfill' failed; the first audited write of each organisation will chain its history instead. Run it by hand."

# ---------------------------------------------------------------- 4. replace services one at a time
step "Replacing services"
save services
fail_after() {
  save services-failed
  say ""; say "THE NEW VERSION DID NOT COME UP CLEANLY: $1"
  if [ $ADV = 1 ]; then
    die 4 "Database state: fully migrated to the new schema ($NEW_SCHEMA). The previous version ($CUR_VERSION) refuses to start on a database newer than
itself, so it is NOT put back automatically. Look at why the new version fails (docker compose -f deploy/docker-compose.yml logs api),
fix it and run this script again, or restore the way it was before:  ./scripts/upgrade.sh --rollback
(restores ${BACKUP:-<no backup was taken>}; entries made since $STARTED are lost)."
  fi
  say "Database state: unchanged (this upgrade had no migrations)."
  say "Putting the previous images back (your data is not touched)..."
  if rollback_images "$FROM_TAG"; then
    die 4 "The previous version ($CUR_VERSION) is running again on the migrated database.
To also undo the migrations, restore the backup:  ./scripts/upgrade.sh --rollback   (loses entries since $STARTED)"
  fi
  die 4 "The previous images did not start either. The backup is ${BACKUP:-absent}.
Restore it and the previous images with:  ./scripts/upgrade.sh --rollback   (loses entries since $STARTED). Logs: docker compose -f deploy/docker-compose.yml logs api"
}
export_target; ATLAS_AUTO_MIGRATE=false; export ATLAS_AUTO_MIGRATE
for s in api worker web; do
  say "Replacing $s..."
  compose up -d --no-deps --wait --wait-timeout "$TIMEOUT" "$s" || fail_after "service $s did not become healthy within ${TIMEOUT}s"
done

# ---------------------------------------------------------------- 5. verify
step "Verifying"
end=$(( $(date +%s) + TIMEOUT )); good=0
while [ "$(date +%s)" -lt "$end" ]; do
  v=$(api_get /version 2>/dev/null || true)
  if [ "$(printf '%s' "$v" | jget version)" = "$NEW_VERSION" ] && [ "$(printf '%s' "$v" | jget schema_version)" = "$NEW_SCHEMA" ] && api_get /readyz >/dev/null 2>&1; then good=1; break; fi
  sleep 2
done
[ $good = 1 ] || fail_after "/version did not report $NEW_VERSION at schema $NEW_SCHEMA with /readyz ok within ${TIMEOUT}s"
compose exec -T web wget -qO- http://127.0.0.1:3000/ >/dev/null 2>&1 || fail_after "the web app does not answer"
via=$(compose exec -T web wget -qO- http://127.0.0.1:3000/api/version 2>/dev/null || true)
[ "$(printf '%s' "$via" | jget version)" = "$NEW_VERSION" ] || fail_after "the web app cannot reach the API (/api/version)"
printf '%s\n' "$(compose ps --status running --services)" | grep -qx caddy || fail_after "the proxy (caddy) is not running"

# ---------------------------------------------------------------- done
sed "s|^ATLAS_VERSION=.*|ATLAS_VERSION=$TO|" "$ENVF" > "$ENVF.tmp" && cat "$ENVF.tmp" > "$ENVF" && rm -f "$ENVF.tmp"
grep -q '^ATLAS_VERSION=' "$ENVF" || printf 'ATLAS_VERSION=%s\n' "$TO" >> "$ENVF"
save done
step "Done"
say "Atlas $CUR_VERSION -> $NEW_VERSION, schema $CUR_SCHEMA -> $NEW_SCHEMA, in $(( $(date +%s) - T0 )) s."
say "The pre-upgrade backup is $BACKUP. Undo (loses newer entries): ./scripts/upgrade.sh --rollback"
old=$(ls -1t "$BACKUPS"/atlas-*.dump 2>/dev/null | tail -n +6 || true)
if [ -n "$old" ]; then
  if [ $PRUNE = 1 ]; then printf '%s\n' "$old" | while IFS= read -r f; do rm -f "$f"; done; say "Pruned $(printf '%s\n' "$old" | wc -l | tr -d ' ') older backup(s); the 5 newest are kept."
  else say "$(printf '%s\n' "$old" | wc -l | tr -d ' ') backup(s) older than the newest 5 are kept; run with --prune to delete them."; fi
fi
