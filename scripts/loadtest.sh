#!/bin/sh
# Load test on a SCRATCH stack (tools/loadtest/README.md, docs/operations/capacity.md): starts its own Postgres container (2 CPU / 4 GB, port 55432),
# its own database, a RELEASE API on 127.0.0.1:3300, seeds a named data size, runs the load generator, samples CPU and memory,
# and tears everything down. It never touches the dev containers, the `atlas` databases or ports 3000/5173/5432.
#   scripts/loadtest.sh smoke        about 1 minute: 10 users on the small data size
#   scripts/loadtest.sh standard     about 12 minutes: 50 users on the medium data size
# Settings (environment): LT_SCALE (1 small, 10 medium, 100 large), LT_USERS, LT_DURATION, LT_THINK_MS, LT_POOL (API pool, 20),
# LT_OUT (results folder), LT_KEEP=1 (leave the stack running after the run, remove with LT_DOWN=1 scripts/loadtest.sh).
set -eu
cd "$(dirname "$0")/.."
PATH="$HOME/.cargo/bin:$PATH"
NAME=atlas-loadtest-pg PORT=55432 API=127.0.0.1:3300
DB_URL="postgres://atlas:lt@localhost:$PORT/atlas_lt"
PROFILE=${1:-smoke}
WORK=${TMPDIR:-/tmp}/atlas-loadtest
psql_lt() { docker exec -i $NAME psql -U atlas -d atlas_lt -v ON_ERROR_STOP=1 -q "$@"; }
down() {
  # Only the API this script started (its pid file), never another release API on the machine.
  [ ! -f "$WORK/api.pid" ] || { kill "$(cat "$WORK/api.pid")" 2>/dev/null || true; rm -f "$WORK/api.pid"; }
  docker rm -f $NAME >/dev/null 2>&1 || true
  docker volume rm atlas_loadtest_pgdata >/dev/null 2>&1 || true
}
[ -z "${LT_DOWN:-}" ] || { down; echo "scratch stack removed"; exit 0; }
case $PROFILE in
  smoke) SCALE=${LT_SCALE:-1} USERS=${LT_USERS:-10} DURATION=${LT_DURATION:-40} WARMUP=10 RAMP=5 THINK=${LT_THINK_MS:-1000} ;;
  standard) SCALE=${LT_SCALE:-10} USERS=${LT_USERS:-50} DURATION=${LT_DURATION:-600} WARMUP=30 RAMP=30 THINK=${LT_THINK_MS:-5000} ;;
  *) echo "profile: smoke or standard"; exit 2 ;;
esac
OUT=${LT_OUT:-$WORK/out-$PROFILE}; mkdir -p "$WORK" "$OUT"
[ -z "${LT_KEEP:-}" ] && trap down EXIT INT TERM

echo "== building (release)"; cargo build --release -p atlas-api -p atlas-loadtest
TARGET=${CARGO_TARGET_DIR:-target}
echo "== scratch Postgres"
down
docker run -d --name $NAME --cpus=2 --memory=4g -e POSTGRES_USER=atlas -e POSTGRES_PASSWORD=lt -e POSTGRES_DB=atlas_lt -p $PORT:5432 \
  -v atlas_loadtest_pgdata:/var/lib/postgresql/data postgres:17 -c shared_buffers=1GB -c effective_cache_size=3GB -c max_connections=200 \
  -c work_mem=16MB -c maintenance_work_mem=256MB -c shared_preload_libraries=pg_stat_statements -c max_wal_size=4GB -c random_page_cost=1.1 >/dev/null
until docker exec $NAME pg_isready -U atlas -d atlas_lt >/dev/null 2>&1; do sleep 1; done; sleep 2
[ -f "$WORK/key.pem" ] || openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -out "$WORK/key.pem" 2>/dev/null
echo "== migrate and seed (scale $SCALE)"
sqlx migrate run --database-url "$DB_URL" --source database/migrations >/dev/null
psql_lt < database/seeds/dev.sql >/dev/null
psql_lt -v issuer=http://localhost:5173 < database/seeds/dev-native.sql >/dev/null
psql_lt -v scale="$SCALE" -v issuer=http://localhost:5173 < database/seeds/loadtest.sql
psql_lt -At -c "select 'database size: ' || pg_size_pretty(pg_database_size('atlas_lt'))" | tee "$OUT/db-size.txt"
echo "== API (release, pool ${LT_POOL:-20}, rate limit off)"
DATABASE_URL=$DB_URL ATLAS_API_ADDR=$API ATLAS_PUBLIC_URL=http://localhost:5173 ATLAS_SIGNING_KEY_FILE="$WORK/key.pem" ATLAS_RATE_LIMIT_PER_MIN=0 \
  ATLAS_DB_MAX_CONNECTIONS=${LT_POOL:-20} ATLAS_METRICS_TOKEN=lt nohup "$TARGET/release/atlas-api" >"$OUT/api.log" 2>&1 &
APIPID=$!
echo $APIPID >"$WORK/api.pid"
until curl -sf http://$API/readyz >/dev/null; do sleep 0.5; done

# Samples every 5 s: API CPU% and RSS, Postgres CPU% and memory, connections, pool state.
( echo "t,api_cpu,api_rss_kb,pg_cpu,pg_mem,pg_conns,pool_active"
  while kill -0 $APIPID 2>/dev/null; do
    p=$(ps -o %cpu=,rss= -p $APIPID | awk '{print $1","$2}')
    d=$(docker stats --no-stream --format '{{.CPUPerc}},{{.MemUsage}}' $NAME | sed 's/ \/ [^,]*$//; s/%//')
    c=$(psql_lt -At -c "select count(*) from pg_stat_activity where datname='atlas_lt'")
    a=$(curl -s -H 'authorization: Bearer lt' http://$API/metrics | awk -F' ' '/state="active"/{print $2}')
    echo "$(date +%s),$p,$d,$c,$a"; sleep 3
  done ) >"$OUT/samples.csv" 2>/dev/null &
SAMPLER=$!
echo "== running $PROFILE: $USERS users, ${DURATION}s"
"$TARGET/release/atlas-loadtest" --base http://$API --users "$USERS" --duration "$DURATION" --warmup $WARMUP --ramp $RAMP --think-ms "$THINK" \
  --out "$OUT" --label "$PROFILE scale $SCALE"
kill $SAMPLER 2>/dev/null || true
echo "results: $OUT/summary.md, summary.json, samples.csv"
