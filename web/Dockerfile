# Solvent web app — multi-stage build for the Next.js (App Router) frontend.
#
# Build from the `web/` directory:
#     docker build -t solvent-web web/
#
# The web app is a THIN frontend over the backend API: it holds no database or
# contract credentials of its own. Its only runtime config is which backend to
# call and which custodian to show — see web/.env.example:
#     SOLVENT_BACKEND_URL    (e.g. http://solvent-backend:8080)
#     SOLVENT_CUSTODIAN_SLUG (e.g. demo)
# Both are read by server-side route handlers at request time, so they are
# supplied as runtime env (NOT baked at build time):
#     -e SOLVENT_BACKEND_URL=... -e SOLVENT_CUSTODIAN_SLUG=...
#
# This image runs `next start` against the regular `.next` build output (the
# next.config.mjs here does not set `output: 'standalone'`, so we ship the
# production node_modules rather than the standalone server bundle).

# Node 22 is the current LTS line ("Jod"); package.json targets @types/node 22.
ARG NODE_VERSION=22-bookworm-slim

# ------------------------------ deps stage ---------------------------------
# Install dependencies against the committed lockfile for a reproducible tree.
FROM node:${NODE_VERSION} AS deps
WORKDIR /app
COPY package.json package-lock.json ./
RUN npm ci

# ----------------------------- builder stage -------------------------------
FROM node:${NODE_VERSION} AS builder
WORKDIR /app
ENV NEXT_TELEMETRY_DISABLED=1
COPY --from=deps /app/node_modules ./node_modules
COPY . .
RUN npm run build

# Drop dev dependencies so only the production tree ships to the runtime stage.
RUN npm prune --omit=dev

# ----------------------------- runtime stage -------------------------------
FROM node:${NODE_VERSION} AS runtime
WORKDIR /app
ENV NODE_ENV=production \
    NEXT_TELEMETRY_DISABLED=1 \
    PORT=3000

# Built artifacts + production deps + the config `next start` needs.
COPY --from=builder /app/.next ./.next
COPY --from=builder /app/node_modules ./node_modules
COPY --from=builder /app/package.json ./package.json
COPY --from=builder /app/next.config.mjs ./next.config.mjs

# The node:*-slim images ship a non-root `node` user; run as it.
USER node

EXPOSE 3000

# `npm start` -> `next start` (see package.json), honoring PORT.
CMD ["npm", "run", "start"]
