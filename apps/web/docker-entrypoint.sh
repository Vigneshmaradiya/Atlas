#!/bin/sh
# Swaps the build-time placeholders for the real OIDC settings, then starts the server.
set -eu
: "${OIDC_AUTHORITY:?set OIDC_AUTHORITY (public URL of the realm, e.g. https://id.example.com/realms/atlas)}"
OIDC_CLIENT_ID="${OIDC_CLIENT_ID:-atlas-web}"
case "$OIDC_AUTHORITY$OIDC_CLIENT_ID" in *[\|\&\\]*) echo "OIDC settings must not contain | & or \\" >&2; exit 1 ;; esac
grep -rlE '__ATLAS_OIDC_(AUTHORITY|CLIENT_ID)__' .next server.js 2>/dev/null | while read -r f; do
  sed -i "s|__ATLAS_OIDC_AUTHORITY__|$OIDC_AUTHORITY|g; s|__ATLAS_OIDC_CLIENT_ID__|$OIDC_CLIENT_ID|g" "$f"
done
exec "$@"
