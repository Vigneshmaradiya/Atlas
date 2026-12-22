#!/bin/sh
# Creates the first organisation and its administrator in a running stack.
# Usage: ./scripts/create-first-admin.sh "Organisation name" admin@example.com
# Makes the tenant, the standard roles and the admin in Postgres, then prints a one-time link (valid 30 minutes) where the
# administrator chooses a password. No password is ever printed or stored by this script; the token is stored hashed. The
# company, chart, units and warehouse come from the setup wizard in the app. Run once per organisation; the admin
# then adds everyone else in the UI.
# If the email already belongs to an account that predates Atlas's own sign-in (another issuer, ADR 0025), no organisation is
# made: that account gets the link instead and becomes a normal Atlas account when the password is chosen.
set -eu
cd "$(dirname "$0")/.."
[ $# -eq 2 ] || { echo 'usage: create-first-admin.sh "Organisation name" admin@example.com' >&2; exit 1; }
ORG=$1 EMAIL=$2
case "$EMAIL" in *[\'\"\ ]*|"") echo "unusual characters in the email" >&2; exit 1 ;; esac
case "$EMAIL" in *@*) ;; *) echo "that does not look like an email address" >&2; exit 1 ;; esac
set -a; . ./.env; set +a
PSQL="docker compose exec -T postgres psql -U atlas -d ${ATLAS_DB:-atlas} -v ON_ERROR_STOP=1 -q"

# The link base and the token issuer are the same address, no trailing slash: ATLAS_PUBLIC_URL (a self-host install calls it ATLAS_WEB_URL).
PUBLIC=${ATLAS_PUBLIC_URL:-${ATLAS_WEB_URL:-}}
[ -n "$PUBLIC" ] || { echo "set ATLAS_PUBLIC_URL in .env (the address people use for Atlas)" >&2; exit 1; }
PUBLIC=${PUBLIC%/}
TOKEN=$(openssl rand -hex 32)
# psql only substitutes :variables in statements read from stdin, not in -c.
HERE=$(echo "SELECT count(*) FROM users WHERE lower(email) = lower(:'email') AND issuer = :'issuer'" | $PSQL -t -A -v "email=$EMAIL" -v "issuer=$PUBLIC")
[ "$HERE" = 0 ] || { echo "$EMAIL already has an account here. An administrator can copy a reset link from Users in the app." >&2; exit 1; }
OLD=$(echo "SELECT count(*) FROM users WHERE lower(email) = lower(:'email')" | $PSQL -t -A -v "email=$EMAIL")
if [ "$OLD" = 1 ]; then
  # The token reaches psql on stdin as a variable, never on a command line (where `ps` would show it).
  $PSQL -v "email=$EMAIL" -v "token=$TOKEN" <<'SQL'
UPDATE password_resets SET used_at = now() WHERE used_at IS NULL AND user_id IN (SELECT id FROM users WHERE lower(email) = lower(:'email'));
INSERT INTO password_resets (tenant_id, user_id, token_hash, expires_at)
SELECT u.tenant_id, u.id, encode(sha256(convert_to(:'token', 'UTF8')), 'hex'), now() + interval '30 minutes'
FROM users u WHERE lower(u.email) = lower(:'email');
SQL
  echo "$EMAIL already exists (from before Atlas's own sign-in). Open this link within 30 minutes to choose a password:"
  echo "$PUBLIC/reset-password?token=$TOKEN"
  exit 0
fi
[ "$OLD" = 0 ] || { echo "$EMAIL belongs to several accounts; copy a reset link for the right one from Users in the app." >&2; exit 1; }
$PSQL -o /dev/null -v "org=$ORG" -v "email=$EMAIL" -v "issuer=$PUBLIC" -v "token=$TOKEN" <<'SQL'
BEGIN;
WITH t AS (INSERT INTO tenants (name) VALUES (:'org') RETURNING id)
INSERT INTO users (tenant_id, issuer, subject, email, display_name) SELECT id, :'issuer', gen_random_uuid()::text, lower(:'email'), 'Administrator' FROM t;
SELECT atlas_seed_standard_roles(id) FROM tenants WHERE name = :'org';
INSERT INTO user_roles (tenant_id, user_id, role_id)
SELECT u.tenant_id, u.id, r.id FROM users u JOIN roles r ON r.tenant_id = u.tenant_id AND r.name = 'admin' AND r.standard
WHERE lower(u.email) = lower(:'email') AND u.issuer = :'issuer';
INSERT INTO password_resets (tenant_id, user_id, token_hash, expires_at)
SELECT u.tenant_id, u.id, encode(sha256(convert_to(:'token', 'UTF8')), 'hex'), now() + interval '30 minutes'
FROM users u WHERE lower(u.email) = lower(:'email') AND u.issuer = :'issuer';
COMMIT;
SQL
echo "Created organisation '$ORG' with administrator $EMAIL."
echo "Open this link within 30 minutes to choose a password:"
echo "$PUBLIC/reset-password?token=$TOKEN"
