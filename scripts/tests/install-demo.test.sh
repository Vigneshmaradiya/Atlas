#!/bin/sh
# install.sh --demo / --demo-days / --trust-proxy / --mem-gb: what lands in deploy/.env, that re-runs replace instead of duplicate, that
# --dry-run changes nothing and that bad numbers are refused. Runs the real script in a throwaway copy with a stub `docker`; nothing starts.
# Usage: sh scripts/tests/install-demo.test.sh
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
mkdir -p "$T/scripts" "$T/deploy" "$T/bin"
cp "$ROOT/scripts/install.sh" "$T/scripts/"; cp "$ROOT/deploy/.env.example" "$T/deploy/"
printf '#!/bin/sh\nexit 0\n' > "$T/bin/docker"; chmod +x "$T/bin/docker"
run() { PATH="$T/bin:$PATH" sh "$T/scripts/install.sh" "$@" 2>&1; }
val() { grep "^$1=" "$T/deploy/.env" | cut -d= -f2-; }
count() { grep -c "^$1=" "$T/deploy/.env" || true; }
fail() { echo "FAIL: $*" >&2; exit 1; }

# 1. A dry run prints the plan and writes nothing.
out=$(run --dry-run --demo --domain demo.example.org --admin "Acme" a@b.co --mem-gb 12 --demo-days 3)
[ ! -e "$T/deploy/.env" ] || fail "dry run wrote deploy/.env"
for want in "set ATLAS_DEMO=1" "set ATLAS_SIGNUP=open" "set ATLAS_DEMO_DAYS=3" "set PG_SHARED_BUFFERS=1536MB" "set PG_EFFECTIVE_CACHE_SIZE=6144MB" "seed the shared demo organisation"; do
  printf %s "$out" | grep -q "$want" || fail "dry run does not mention: $want"
done

# 2. A real (stubbed) run without --admin: settings written once, a note about the missing organisation, no demo seed attempted.
out=$(run --demo --demo-days 3 --trust-proxy 2 --mem-gb 12)
[ "$(val ATLAS_DEMO)" = 1 ] && [ "$(val ATLAS_SIGNUP)" = open ] && [ "$(val ATLAS_DEMO_DAYS)" = 3 ] || fail "demo settings missing"
[ "$(val ATLAS_DEMO_MAX_ORGS)" = 100 ] && [ "$(val ATLAS_DEMO_MAX_USERS)" = 300 ] || fail "caps missing"
[ "$(val ATLAS_TRUST_PROXY)" = 2 ] && [ "$(val PG_SHARED_BUFFERS)" = 1536MB ] && [ "$(val PG_WORK_MEM)" = 16MB ] || fail "proxy or memory settings missing"
printf %s "$out" | grep -q "no organisation of yours exists yet" || fail "no note about making your own organisation first"
# 3. A re-run with other values replaces them; secrets are untouched.
pw=$(val POSTGRES_PASSWORD)
run --demo --demo-days 5 >/dev/null
[ "$(val ATLAS_DEMO_DAYS)" = 5 ] && [ "$(count ATLAS_DEMO_DAYS)" = 1 ] && [ "$(count ATLAS_DEMO)" = 1 ] || fail "re-run duplicated or kept old settings"
[ "$(val POSTGRES_PASSWORD)" = "$pw" ] || fail "re-run changed the database password"
[ -n "$(find "$T/deploy/.env" -perm 600)" ] || fail "deploy/.env is not mode 600"

# 4. Without --demo nothing demo-related is written, and bad numbers are refused.
rm "$T/deploy/.env"; run >/dev/null
[ "$(count ATLAS_DEMO)" = 0 ] && [ "$(count PG_SHARED_BUFFERS)" = 0 ] || fail "a plain install wrote demo or memory settings"
run --signup open >/dev/null; [ "$(val ATLAS_SIGNUP)" = open ] || fail "--signup open not written"
for bad in "--signup maybe" "--demo-days 0" "--demo-days x" "--trust-proxy -1" "--mem-gb 0"; do
  # shellcheck disable=SC2086
  if run $bad >/dev/null; then fail "accepted: $bad"; fi
done
echo "ok: install.sh --demo writes, replaces and refuses as designed"
