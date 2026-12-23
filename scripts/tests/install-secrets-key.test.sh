#!/bin/sh
# install.sh adds ATLAS_SECRETS_KEY (64 hex) to deploy/.env when absent, in a new and in an existing file, and never replaces it.
# Runs the real script in a throwaway copy with a stub `docker`; nothing is started. Usage: sh scripts/tests/install-secrets-key.test.sh
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
mkdir -p "$T/scripts" "$T/deploy" "$T/bin"
cp "$ROOT/scripts/install.sh" "$T/scripts/"; cp "$ROOT/deploy/.env.example" "$T/deploy/"
printf '#!/bin/sh\nexit 0\n' > "$T/bin/docker"; chmod +x "$T/bin/docker"
run() { PATH="$T/bin:$PATH" sh "$T/scripts/install.sh" >/dev/null 2>&1; }
val() { grep '^ATLAS_SECRETS_KEY=' "$T/deploy/.env" | cut -d= -f2-; }
fail() { echo "FAIL: $*" >&2; exit 1; }

run
k=$(val); [ "$(printf %s "$k" | grep -cE '^[0-9a-f]{64}$')" = 1 ] || fail "new install: key is not 64 hex ($k)"
[ "$(grep -c '^ATLAS_SECRETS_KEY=' "$T/deploy/.env")" = 1 ] || fail "new install: key written more than once"
run; [ "$(val)" = "$k" ] || fail "re-run replaced the key"
# An existing file from before this feature, and one with an empty value.
grep -v '^ATLAS_SECRETS_KEY=' "$T/deploy/.env" > "$T/e" && mv "$T/e" "$T/deploy/.env"
run; k2=$(val); [ "$(printf %s "$k2" | grep -cE '^[0-9a-f]{64}$')" = 1 ] || fail "old file: key not added"
[ "$k2" != "$k" ] || fail "old file: same key as before removal"
sed 's/^ATLAS_SECRETS_KEY=.*/ATLAS_SECRETS_KEY=/' "$T/deploy/.env" > "$T/e" && mv "$T/e" "$T/deploy/.env"
run; [ "$(grep -c '^ATLAS_SECRETS_KEY=' "$T/deploy/.env")" = 1 ] && [ "$(printf %s "$(val)" | wc -c | tr -d ' ')" = 64 ] || fail "empty value not replaced"
[ "$(stat -f %Lp "$T/deploy/.env" 2>/dev/null || stat -c %a "$T/deploy/.env")" = 600 ] || fail "deploy/.env is not mode 600"
echo "ok: install.sh generates ATLAS_SECRETS_KEY once"
