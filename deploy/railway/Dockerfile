# Sen3 on Railway: the server with its dashboard, from the repository root.
#
# Same stages as apps/server/Dockerfile, plus a Node stage that builds the
# dashboard into `static/`. No telemetry key is passed, so the binary cannot
# send anonymous telemetry. Railway refuses `VOLUME` and unnamed cache mounts,
# so neither is used; attach the volume at /data in Railway instead.
ARG FEATURES=sqlite

FROM node:24-alpine AS dashboard
RUN corepack enable
WORKDIR /app
COPY . .
RUN pnpm dlx turbo prune @rustrak/dashboard --docker \
    && mkdir /build && cp -R out/json/. /build/ && cp -R out/full/. /build/
WORKDIR /build
RUN pnpm install --frozen-lockfile && pnpm --filter "@rustrak/dashboard..." build

FROM lukemathwalker/cargo-chef:0.1.78-rust-1.100-slim-bookworm@sha256:2d369d25cfee2af64a8352d62e8f27aac046a10868046a507549cbc40ac5bf1d AS chef
RUN apt-get update && apt-get install -y --no-install-recommends build-essential \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app

FROM chef AS planner
COPY apps/server/ .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
ARG FEATURES
# Release profile overrides. The defaults match Cargo.toml (fat LTO, one codegen unit); deploy/oracle passes thin and 16 for a 2-core VM.
ARG CARGO_LTO=true
ARG CARGO_CODEGEN_UNITS=1
ENV CARGO_PROFILE_RELEASE_LTO=${CARGO_LTO} CARGO_PROFILE_RELEASE_CODEGEN_UNITS=${CARGO_CODEGEN_UNITS}
COPY --from=planner /app/recipe.json recipe.json
COPY apps/server/.cargo .cargo
RUN cargo chef cook --release --locked --no-default-features --features ${FEATURES} --recipe-path recipe.json
COPY apps/server/ .
RUN cargo build --release --locked --no-default-features --features ${FEATURES}
RUN mkdir -p /data /data/sourcemaps && chown -R 65532:65532 /data
COPY --from=dashboard /build/apps/dashboard/dist /app/static
RUN chown -R 65532:65532 /app/static

FROM gcr.io/distroless/cc-debian12:nonroot
WORKDIR /app
COPY --from=builder /app/target/release/rustrak /app/rustrak
COPY --chown=65532:65532 --from=builder /app/static /app/static
COPY --chown=65532:65532 --from=builder /data /data
ENV INGEST_DIR=/data/ingest
ENV RUSTRAK_PLUGINS_DIR=/data/plugins
EXPOSE 8080
USER nonroot
CMD ["/app/rustrak"]
