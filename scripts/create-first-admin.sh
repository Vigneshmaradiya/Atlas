#!/bin/sh
# Creates the first organisation and its administrator in a running stack.
# Usage: ./scripts/create-first-admin.sh "Organisation name" admin@example.com
# Native sign-in (ATLAS_IDENTITY=native, the default for a new install, ADR 0046): makes the tenant, the standard roles and the
# admin in Postgres, then prints a one-time link (valid 30 minutes) where the administrator chooses a password. No password is
# ever printed or stored by this script; the token is stored hashed.
# Keycloak (ATLAS_IDENTITY=keycloak, or ATLAS_KEYCLOAK_URL set and ATLAS_IDENTITY unset): makes the user in Keycloak with a
# temporary password changed at first sign-in. Either way the company, chart, units and warehouse come from the setup wizard
# in the app (ADR 0037). Run once per organisation; the admin then adds everyone else in the UI.
set -eu
cd "$(dirname "$0")/.."
[ $# -eq 2 ] || { echo 'usage: create-first-admin.sh "Organisation name" admin@example.com' >&2; exit 1; }
ORG=$1 EMAIL=$2
case "$EMAIL" in *[\'\"\ ]*|"") echo "unusual characters in the email" >&2; exit 1 ;; esac
case "$EMAIL" in *@*) ;; *) echo "that does not look like an email address" >&2; exit 1 ;; esac
set -a; . ./.env; set +a
PSQL="docker compose exec -T postgres psql -U atlas -d ${ATLAS_DB:-atlas} -v ON_ERROR_STOP=1 -q"

# The same rule the API uses: ATLAS_IDENTITY, else keycloak when an OIDC issuer is configured, else native.
if [ "${ATLAS_IDENTITY:-}" = keycloak ] || { [ -z "${ATLAS_IDENTITY:-}" ] && { [ -n "${OIDC_ISSUER:-}" ] || [ -n "${ATLAS_KEYCLOAK_URL:-}" ]; }; }; then
  PASSWORD=$(openssl rand -hex 8)
  KC="docker compose exec -T keycloak /opt/keycloak/bin/kcadm.sh"
  $KC config credentials --server http://localhost:8080 --realm master \
    --user "${KEYCLOAK_ADMIN_USER:-admin}" --password "$KEYCLOAK_ADMIN_PASSWORD" >/dev/null
  SUBJECT=$($KC create users -r atlas -i -s "username=$EMAIL" -s "email=$EMAIL" -s emailVerified=true -s enabled=true \
    -s firstName=Admin -s "lastName=$ORG")
  $KC set-password -r atlas --userid "$SUBJECT" --new-password "$PASSWORD" --temporary

  # psql variables keep the organisation name out of the SQL text (no quoting issues, no injection).
  $PSQL -v "org=$ORG" -v "email=$EMAIL" -v "subject=$SUBJECT" -v "issuer=$ATLAS_KEYCLOAK_URL/realms/atlas" <<'SQL'
BEGIN;
WITH t AS (INSERT INTO tenants (name) VALUES (:'org') RETURNING id)
INSERT INTO users (tenant_id, issuer, subject, email, display_name) SELECT id, :'issuer', :'subject', :'email', 'Administrator' FROM t;
SELECT atlas_seed_standard_roles(id) FROM tenants WHERE name = :'org';
INSERT INTO user_roles (tenant_id, user_id, role_id)
SELECT u.tenant_id, u.id, r.id FROM users u JOIN roles r ON r.tenant_id = u.tenant_id AND r.name = 'admin' AND r.standard
WHERE u.subject = :'subject';
COMMIT;
SQL
  echo "Created organisation '$ORG'. Sign in at $ATLAS_WEB_URL as $EMAIL"
  echo "Temporary password (change it at first sign-in): $PASSWORD"
  exit 0
fi

# Native sign-in. The link base and the token issuer are the same address: ATLAS_PUBLIC_URL, no trailing slash.
: "${ATLAS_PUBLIC_URL:?set ATLAS_PUBLIC_URL in .env (the address people use for Atlas)}"
PUBLIC=${ATLAS_PUBLIC_URL%/}
TOKEN=$(openssl rand -hex 32)
# psql only substitutes :variables in statements read from stdin, not in -c.
EXISTS=$(echo "SELECT count(*) FROM users WHERE lower(email) = lower(:'email') AND issuer = :'issuer'" | $PSQL -t -A -v "email=$EMAIL" -v "issuer=$PUBLIC")
[ "$EXISTS" = 0 ] || { echo "$EMAIL already has an account here. An administrator can copy a reset link from Users in the app." >&2; exit 1; }
# The token reaches psql on stdin as a variable, never on a command line (where `ps` would show it).
$PSQL -v "org=$ORG" -v "email=$EMAIL" -v "issuer=$PUBLIC" -v "token=$TOKEN" <<'SQL'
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
