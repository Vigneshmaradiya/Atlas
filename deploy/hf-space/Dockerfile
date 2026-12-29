# Atlas in ONE container for a Hugging Face Space (ADR 0045): Postgres, the API, the worker and the web server together.
# Build from the repository root:  docker build -f deploy/hf-space/Dockerfile -t atlas-space .
# Run locally:  docker run --rm -p 7860:7860 -e ATLAS_PUBLIC_URL=http://localhost:7860 atlas-space
# The disk is NOT kept between restarts: the demo is seeded again at every start (a few minutes). Not for real data.
FROM rust:1-bookworm AS api
WORKDIR /src
COPY . .
ARG ATLAS_GIT_SHA=
ENV ATLAS_GIT_SHA=$ATLAS_GIT_SHA
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/src/target \
    cargo build --release -p atlas-api -p atlas-worker \
 && cp target/release/atlas-api target/release/atlas-worker /usr/local/bin/

# Debian (not Alpine) so the node binary copied below runs in the final, Debian-based image.
FROM node:22-bookworm-slim AS web
WORKDIR /app
COPY apps/web/package.json apps/web/package-lock.json ./
RUN npm ci
COPY apps/web .
# The web server forwards /api to the API in the same container.
ENV ATLAS_STANDALONE=1 ATLAS_API_URL=http://127.0.0.1:3000
RUN npm run build

FROM postgres:17-bookworm
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl openssl \
 && rm -rf /var/lib/apt/lists/* && useradd --create-home --uid 1000 user
COPY --from=web /usr/local/bin/node /usr/local/bin/node
COPY --from=api /usr/local/bin/atlas-api /usr/local/bin/atlas-worker /usr/local/bin/
COPY --from=web --chown=user:user /app/.next/standalone /app
COPY --from=web --chown=user:user /app/.next/static /app/.next/static
COPY --from=web --chown=user:user /app/public /app/public
COPY tools/seed-demo /seed
COPY deploy/hf-space/entrypoint.sh /entrypoint.sh
# Hugging Face runs the container as user 1000 and sends traffic to port 7860.
USER 1000
ENV HOME=/home/user PORT=7860 HOSTNAME=0.0.0.0
EXPOSE 7860
ENTRYPOINT ["/bin/bash", "/entrypoint.sh"]
