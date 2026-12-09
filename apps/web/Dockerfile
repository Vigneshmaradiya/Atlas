# Atlas web image (Next.js standalone server). Build: docker build -f apps/web/Dockerfile apps/web
FROM node:22-alpine AS build
WORKDIR /app
COPY package.json package-lock.json ./
RUN npm ci
COPY . .
# NEXT_PUBLIC_* values are inlined into the JavaScript at build time, so the image is built with placeholders that
# docker-entrypoint.sh swaps for the real settings when the container starts. /api is proxied to ATLAS_API_URL,
# which Next also bakes in at build time: the default is the Compose service name `api`.
ARG ATLAS_API_URL=http://api:3000
ENV ATLAS_STANDALONE=1 ATLAS_API_URL=$ATLAS_API_URL \
    NEXT_PUBLIC_OIDC_AUTHORITY=__ATLAS_OIDC_AUTHORITY__ NEXT_PUBLIC_OIDC_CLIENT_ID=__ATLAS_OIDC_CLIENT_ID__
RUN npm run build

FROM node:22-alpine
ENV NODE_ENV=production PORT=3000 HOSTNAME=0.0.0.0
WORKDIR /app
COPY --from=build --chown=node:node /app/.next/standalone ./
COPY --from=build --chown=node:node /app/.next/static ./.next/static
COPY --from=build --chown=node:node /app/public ./public
COPY --chown=node:node docker-entrypoint.sh /docker-entrypoint.sh
USER node
EXPOSE 3000
HEALTHCHECK --interval=10s --timeout=3s --start-period=10s --retries=5 CMD wget -qO- http://127.0.0.1:3000/ >/dev/null || exit 1
ENTRYPOINT ["/bin/sh", "/docker-entrypoint.sh"]
CMD ["node", "server.js"]
