#!/bin/sh
# Creates the first organisation and its administrator in a running production stack.
# Usage: ./scripts/create-first-admin.sh "Organisation name" admin@example.com
# Makes the user in Keycloak (temporary password, changed at first sign-in), then the tenant, the standard roles and
# the admin link in Postgres. The company, chart, units and warehouse come from the setup wizard in the app (ADR 0037). Run once per organisation; the admin then adds everyone else in the UI.
set -eu
cd "$(dirname "$0")/.."
[ $# -eq 2 ] || { echo 'usage: create-first-admin.sh "Organisation name" admin@example.com' >&2; exit 1; }
ORG=$1 EMAIL=$2
case "$EMAIL" in *[\'\"\ ]*|"") echo "unusual characters in the email" >&2; exit 1 ;; esac
set -a; . ./.env; set +a
PASSWORD=$(openssl rand -hex 8)

KC="docker compose exec -T keycloak /opt/keycloak/bin/kcadm.sh"
$KC config credentials --server http://localhost:8080 --realm master \
  --user "${KEYCLOAK_ADMIN_USER:-admin}" --password "$KEYCLOAK_ADMIN_PASSWORD" >/dev/null
SUBJECT=$($KC create users -r atlas -i -s "username=$EMAIL" -s "email=$EMAIL" -s emailVerified=true -s enabled=true \
  -s firstName=Admin -s "lastName=$ORG")
$KC set-password -r atlas --userid "$SUBJECT" --new-password "$PASSWORD" --temporary

# psql variables keep the organisation name out of the SQL text (no quoting issues, no injection).
docker compose exec -T postgres psql -U atlas -d atlas -v ON_ERROR_STOP=1 -q \
  -v "org=$ORG" -v "email=$EMAIL" -v "subject=$SUBJECT" -v "issuer=$ATLAS_KEYCLOAK_URL/realms/atlas" <<'SQL'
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
