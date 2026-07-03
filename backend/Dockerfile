# Solvent backend — multi-stage build for the `solvent-backend` axum service.
#
# Build context: this expects to be built from the BACKEND crate directory, e.g.
#     docker build -t solvent-backend backend/
# The backend is a standalone Cargo project (its own Cargo.lock); it depends on
# the sibling `crypto/` crate by path. If you build from `backend/` only, that
# path dependency is not present, so build from the REPO ROOT with this file:
#     docker build -f backend/Dockerfile -t solvent-backend .
# (`.dockerignore` keeps target/ and secrets out of the context either way.)
#
# ---------------------------------------------------------------------------
# RUNTIME DEPENDENCIES NOT BAKED INTO THIS IMAGE (must be provided at run time)
# ---------------------------------------------------------------------------
# The backend shells out to two external programs for authoritative on-chain
# work. Neither is a Rust dependency, so neither is in this image by default:
#
#   1. `stellar` CLI (env STELLAR_CLI, default `stellar`) — used for the
#      authoritative on-chain reads/submits. It must be on PATH in the runtime
#      container. It is a large, separately-versioned toolchain; install it in a
#      derived image or mount it in. Example (pin the version you deploy):
#          cargo install --locked stellar-cli --version <X.Y.Z>
#      or copy a prebuilt static binary to /usr/local/bin/stellar.
#
#   2. `solvent` host binary (env SOLVENT_HOST_BIN) — the prover worker shells
#      out to it to run the real RISC Zero proof and submit it. It is built from
#      the `host/` crate (NOT part of this image) and pulls in the RISC Zero
#      toolchain + (for the Groth16 wrap) Docker. Build it separately and mount
#      it in, then point SOLVENT_HOST_BIN at the mount, e.g.
#          -e SOLVENT_HOST_BIN=/opt/solvent/host \
#          -v /path/to/host/target/release/solvent:/opt/solvent/host:ro
#      If SOLVENT_HOST_BIN is unset/absent the API still serves reads; only the
#      prover worker needs it.
#
# All other configuration comes from environment variables — see
# backend/.env.example for the full, validated list (BIND_ADDR,
# CORS_ALLOW_ORIGINS, DATABASE_URL, ADMIN_API_KEY, STELLAR_*, HORIZON_URL,
# PROVER_WORK_DIR, *_INTERVAL_SECS). Every required value is checked at startup.
# ---------------------------------------------------------------------------

# ----------------------------- builder stage -------------------------------
FROM rust:1.84-bookworm AS builder
WORKDIR /build

# The backend depends on the sibling crypto/ crate by relative path, so copy
# both into the build. Layout under /build mirrors the repo so `path = "../crypto"`
# resolves.
COPY crypto/ ./crypto/
COPY backend/ ./backend/

WORKDIR /build/backend
# --locked: build against the committed Cargo.lock (reproducible deps).
RUN cargo build --release --locked --bin solvent-backend

# ----------------------------- runtime stage -------------------------------
# Slim Debian (matches the bookworm builder's glibc). A distroless base
# (gcr.io/distroless/cc-debian12) also works and is smaller, but Debian slim
# keeps a shell + apt so a derived image can `apt-get install` / `cargo install`
# the `stellar` CLI noted above.
FROM debian:bookworm-slim AS runtime

# rustls is used for all TLS (Neon/Postgres, Horizon, Soroban RPC), so no
# OpenSSL runtime is needed; ca-certificates is required to validate those TLS
# endpoints. tini reaps zombies from the CLI/host subprocesses the workers spawn.
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates tini curl \
 && rm -rf /var/lib/apt/lists/*

# Non-root runtime user.
RUN useradd --system --create-home --uid 10001 solvent

COPY --from=builder /build/backend/target/release/solvent-backend /usr/local/bin/solvent-backend

# Default prover scratch dir (PROVER_WORK_DIR); owned by the non-root user.
RUN mkdir -p /var/lib/solvent/prover && chown -R solvent:solvent /var/lib/solvent
ENV PROVER_WORK_DIR=/var/lib/solvent/prover

# The binary's built-in BIND_ADDR default is 127.0.0.1:8080 (safe for local `cargo
# run`). Inside a container that loopback default is a trap: the server would be
# unreachable from the host/other containers while the loopback HEALTHCHECK below
# still reports "healthy". Bind all interfaces here so the published port works;
# override BIND_ADDR at run time to restrict it.
ENV BIND_ADDR=0.0.0.0:8080

USER solvent

# Matches the default BIND_ADDR port in backend/.env.example (0.0.0.0:8080).
# Override BIND_ADDR to bind elsewhere.
EXPOSE 8080

# Readiness probe for compose/standalone runs (orchestrators like k8s use their
# own HTTP probes against the same endpoint). `/health/ready` returns 503 when the
# database is unreachable, so `curl --fail` reports the container unhealthy then.
# Assumes the default port 8080; adjust if BIND_ADDR's port is overridden.
HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
  CMD curl -fsS http://127.0.0.1:8080/health/ready || exit 1

ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/solvent-backend"]
