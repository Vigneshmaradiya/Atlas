#!/bin/sh
# Checks a RUNNING Atlas from the outside, the way a visitor reaches it: health, readiness, sign-up config, create an organisation,
# sign in, one authenticated call, a 404, a 401 and (in demo mode) "Try with demo data". One PASS/FAIL/SKIP line each; exit 1 if any FAIL.
#   ./scripts/smoke.sh https://atlas.example.com           the public address (the API is reached under /api, as the web app does)
#   ./scripts/smoke.sh http://localhost:3000 --direct      the API itself, no /api prefix
#   ./scripts/smoke.sh https://atlas.example.com --create  also create the test organisation when demo mode is OFF
# The sign-up, sign-in and API-call checks create ONE organisation named "Smoke ..." (address smoke-xxxxxxxx). In demo mode it expires
# by itself, so that is done by default. With demo mode off it would stay for good, so it is done only with --create (--yes); the run
# prints the exact command that removes it. Needs only curl. SKIP is not a failure (sign-up closed, or --create not given).
set -u
URL="" PREFIX="/api" CREATE=0
for a in "$@"; do
  case $a in
    --direct) PREFIX="" ;;
    --create|--yes) CREATE=1 ;;
    -h|--help) sed -n '2,10p' "$0"; exit 0 ;;
    -*) echo "unknown option: $a (see --help)" >&2; exit 2 ;;
    *) URL=${a%/} ;;
  esac
done
[ -n "$URL" ] || { echo "usage: smoke.sh <url> [--direct] [--create]" >&2; exit 2; }
command -v curl >/dev/null 2>&1 || { echo "curl is required" >&2; exit 2; }

T=$(mktemp -d) && trap 'rm -rf "$T"' EXIT
FAILS=0 CODE="" BODY="" ERR=""
pass() { printf 'PASS  %s\n' "$*"; }
skip() { printf 'SKIP  %s\n' "$*"; }
fail() { printf 'FAIL  %s\n' "$*"; FAILS=$((FAILS + 1)); }
# req METHOD PATH [JSON-BODY] [TOKEN]: sets CODE (000 when nothing answered), BODY and ERR (curl's own message).
req() {
  set -- "$1" "$2" "${3:-}" "${4:-}"
  CODE=$(curl -sS -m 20 -o "$T/body" -w '%{http_code}' -X "$1" "$URL$PREFIX$2" \
    ${4:+-H "Authorization: Bearer $4"} ${3:+-H 'Content-Type: application/json' -d "$3"} 2>"$T/err") || CODE=000
  BODY=$(cat "$T/body" 2>/dev/null); ERR=$(tr '\n' ' ' < "$T/err")
}
why() { if [ "$CODE" = 000 ]; then printf 'no answer from %s (%s)' "$URL" "$ERR"; else printf 'HTTP %s %s' "$CODE" "$(printf %s "$BODY" | head -c 200)"; fi; }
field() { printf %s "$BODY" | sed -n "s/.*\"$1\":\"\\([^\"]*\\)\".*/\\1/p" | head -n1; }
# check NAME EXPECTED-CODE METHOD PATH [JSON] [TOKEN]
check() { req "$3" "$4" "${5:-}" "${6:-}"; if [ "$CODE" = "$2" ]; then pass "$1"; else fail "$1: expected $2, got $(why)"; fi; }

echo "Smoke test of $URL"
check "health: $PREFIX/health" 200 GET /health
if [ "$CODE" = 000 ]; then
  echo "Nothing is answering at $URL. Is Atlas running, and is the address (and --direct) right?" >&2
  echo "Result: 1 failed"; exit 1
fi
if [ "$CODE" = 404 ]; then
  echo "A 404 on /health usually means the wrong address form: use the web address for a normal install, or add --direct when the URL is the API itself." >&2
fi
check "ready: $PREFIX/readyz (database reachable, migrations applied)" 200 GET /readyz
check "sign-up config: $PREFIX/signup/config" 200 GET /signup/config
OPEN=$(printf %s "$BODY" | grep -c '"open":true'); DEMO=$(printf %s "$BODY" | grep -c '"demo_days":[0-9]')

ID=$(LC_ALL=C tr -dc 'a-z0-9' < /dev/urandom | head -c 8)
SLUG="smoke-$ID" EMAIL="smoke-$ID@smoke.test" PW="$(LC_ALL=C tr -dc 'A-Za-z0-9' < /dev/urandom | head -c 20)"
if [ "$OPEN" = 0 ]; then
  skip "create organisation, sign in, API call: sign-up is closed here (set ATLAS_SIGNUP=open to test them)"
elif [ "$DEMO" = 0 ] && [ "$CREATE" = 0 ]; then
  skip "create organisation, sign in, API call: demo mode is off, so the test organisation would stay for good. Add --create to make it (the run then prints how to remove it)"
else
  req POST /signup "{\"organisation\":\"Smoke $ID\",\"slug\":\"$SLUG\",\"admin_name\":\"Smoke Test\",\"email\":\"$EMAIL\",\"password\":\"$PW\"}"
  if [ "$CODE" = 200 ] || [ "$CODE" = 201 ]; then
    pass "create organisation $SLUG"
    if [ "$DEMO" = 1 ]; then echo "      created organisation $SLUG ($EMAIL); demo mode deletes it by itself after the demo period"
    else echo "      created organisation $SLUG ($EMAIL); it does NOT expire. Remove it on the server: docker compose -f deploy/docker-compose.yml exec api atlas-api demo drop $SLUG --force"; fi
    req POST /auth/login "{\"email\":\"$EMAIL\",\"password\":\"$PW\"}"
    TOKEN=$(field access_token)
    if [ "$CODE" = 200 ] && [ -n "$TOKEN" ]; then
      pass "sign in as $EMAIL"
      check "authenticated call: GET $PREFIX/me" 200 GET /me "" "$TOKEN"
    else fail "sign in: expected 200 with a token, got $(why)"; fi
  else fail "create organisation: expected 200, got $(why)"; fi
fi
check "unknown path answers 404" 404 GET "/no-such-route-$ID"
check "no token answers 401: GET $PREFIX/me" 401 GET /me

req POST /demo/try '{}'
if [ "$DEMO" = 1 ]; then
  if [ "$CODE" = 200 ] && [ -n "$(field access_token)" ]; then pass "demo mode: Try with demo data signs a visitor in"
  elif [ "$CODE" = 503 ]; then fail "demo mode: the shared demo organisation is not seeded yet (run ./scripts/demo-reset.sh --selfhost, or without it on a source checkout): $(why)"
  else fail "demo mode: expected 200, got $(why)"; fi
elif [ "$CODE" = 404 ]; then pass "demo mode is off: POST $PREFIX/demo/try answers 404"
else fail "demo mode is off but POST $PREFIX/demo/try answered $(why)"; fi

if [ "$FAILS" = 0 ]; then echo "Result: all checks passed"; exit 0; fi
echo "Result: $FAILS failed"; exit 1
