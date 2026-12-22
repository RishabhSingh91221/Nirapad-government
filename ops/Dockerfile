# NIRAPAD server image (Phase 0 shadow). Multi-stage, non-root, no secrets in the image.
#
# Build from the repository root:
#   docker build -f ops/Dockerfile -t nirapad-server .
#
# The image contains three binaries:
#   /app/nirapad-server  API server (default ENTRYPOINT)
#   /app/nirapad-worker  background worker (override the entrypoint to run it)
#   /app/migrate         release step; reads MIGRATION_DATABASE_URL (owner role) only
# Migrations are compiled in from db/migrations, so no SQL files are copied.

ARG RUST_VERSION=1.97.0
ARG DEBIAN_VERSION=bookworm

FROM rust:${RUST_VERSION}-${DEBIAN_VERSION} AS builder
RUN apt-get update \
    && apt-get install -y --no-install-recommends pkg-config libssl-dev \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY shared ./shared
COPY tools ./tools
COPY db ./db
RUN cargo build --release --locked -p nirapad-server \
    && mkdir -p /out \
    && cp target/release/nirapad-server target/release/nirapad-worker target/release/migrate /out/

FROM debian:${DEBIAN_VERSION}-slim AS runtime
# curl is used only by HEALTHCHECK. libssl3 is needed by the webauthn-rs dependency.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl libssl3 \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system --gid 10001 nirapad \
    && useradd --system --uid 10001 --gid nirapad --home-dir /nonexistent --no-create-home --shell /usr/sbin/nologin nirapad
WORKDIR /app
# Binaries are owned by root and are not writable by the runtime user.
COPY --from=builder /out/ /app/
ENV LISTEN_ADDR=0.0.0.0:8080 \
    NIRAPAD_ENV=production
EXPOSE 8080
USER 10001:10001
# /health/ready reports ready when DATABASE_URL is set (see crates/server/src/health.rs).
HEALTHCHECK --interval=30s --timeout=5s --start-period=10s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8080/health/ready -o /dev/null || exit 1
ENTRYPOINT ["/app/nirapad-server"]
