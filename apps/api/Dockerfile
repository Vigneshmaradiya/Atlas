# Atlas API + worker image. Build from the repository root: docker build -f apps/api/Dockerfile .
FROM rust:1-bookworm AS build
WORKDIR /src
COPY . .
# The commit this image was built from, shown by GET /version (optional).
ARG ATLAS_GIT_SHA=
ENV ATLAS_GIT_SHA=$ATLAS_GIT_SHA
# Migrations are embedded into atlas-api by sqlx::migrate!, so the image needs no SQL files at runtime.
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/src/target \
    cargo build --release -p atlas-api -p atlas-worker \
 && cp target/release/atlas-api target/release/atlas-worker /usr/local/bin/

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl \
 && rm -rf /var/lib/apt/lists/* && useradd --system --uid 10001 --no-create-home atlas
COPY --from=build /usr/local/bin/atlas-api /usr/local/bin/atlas-worker /usr/local/bin/
USER 10001
EXPOSE 3000
# The API applies pending migrations on start (unless ATLAS_AUTO_MIGRATE=false), then listens on :3000.
# `atlas-api migrate` applies them and exits: the upgrade script runs that from the new image (ADR 0053).
# The worker runs from this same image: command ["atlas-worker"].
HEALTHCHECK --interval=10s --timeout=3s --start-period=20s --retries=5 CMD curl -fsS http://localhost:3000/health || exit 1
CMD ["atlas-api"]
