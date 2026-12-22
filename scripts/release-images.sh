#!/bin/sh
# Builds the API and web images and pushes them to GHCR by hand (no hosted CI, ADR 0016). The owner runs this.
#   One-time login: a GitHub personal access token (classic) with the write:packages scope, then
#     echo "$GITHUB_TOKEN" | docker login ghcr.io -u <github-user> --password-stdin
#   ./scripts/release-images.sh v0.1.0 [--push] [--latest]
# Without --push it only builds (a rehearsal). Images: <repo>-api (also runs the worker) and <repo>-web.
# Platforms: linux/amd64 and linux/arm64 (arm64 is what Oracle's free Ampere VMs and Raspberry Pis need); the first multi-arch
# build is slow, because arm64 is emulated unless you build on an arm machine. Override with ATLAS_PLATFORMS.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
VERSION=${1:?usage: release-images.sh vX.Y.Z [--push] [--latest]}
shift
REPO=${ATLAS_IMAGE_REPO:-ghcr.io/vigneshmaradiya/atlas}
PLATFORMS=${ATLAS_PLATFORMS:-linux/amd64,linux/arm64}
OUT="--output type=cacheonly"; LATEST=0
for a in "$@"; do
  case $a in --push) OUT="--push" ;; --latest) LATEST=1 ;; *) echo "unknown option $a" >&2; exit 2 ;; esac
done
docker buildx version >/dev/null 2>&1 || { echo "docker buildx is required" >&2; exit 1; }
docker buildx inspect atlas-release >/dev/null 2>&1 || docker buildx create --name atlas-release --driver docker-container >/dev/null
tags() { t="-t $REPO-$1:$VERSION"; [ $LATEST = 0 ] || t="$t -t $REPO-$1:latest"; echo "$t"; }
# shellcheck disable=SC2046
docker buildx build --builder atlas-release --platform "$PLATFORMS" --build-arg "ATLAS_GIT_SHA=$(git -C "$ROOT" rev-parse --short=12 HEAD 2>/dev/null || true)" $(tags api) $OUT -f "$ROOT/apps/api/Dockerfile" "$ROOT"
# shellcheck disable=SC2046
docker buildx build --builder atlas-release --platform "$PLATFORMS" $(tags web) $OUT -f "$ROOT/apps/web/Dockerfile" "$ROOT/apps/web"
echo "done: $REPO-api and $REPO-web at $VERSION"
