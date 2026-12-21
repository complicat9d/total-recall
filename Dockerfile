FROM rust:1.100.1-slim-trixie AS chef
WORKDIR /app

ARG BUILD_PROFILE=release
ARG CARGO_BUILD_JOBS=2
ENV BUILD_PROFILE=${BUILD_PROFILE:-release} \
    CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-2} \
    CARGO_PROFILE_DEV_DEBUG=0

RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential ca-certificates cmake libssl-dev \
    pkg-config protobuf-compiler \
    && rm -rf /var/lib/apt/lists/*

RUN cargo install cargo-chef --locked --version 0.1.78 \
    --profile "$BUILD_PROFILE"

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /app/recipe.json .

RUN cargo chef cook --locked --profile "$BUILD_PROFILE" \
    --recipe-path recipe.json

COPY . .
RUN cargo install --path . --locked --profile "$BUILD_PROFILE" \
    --bin total-recall --root /out

FROM debian:trixie-slim AS runtime
WORKDIR /app

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates libssl3t64 libstdc++6 ffmpeg \
    && rm -rf /var/lib/apt/lists/* \
    && mkdir -p /app/cache \
    && chown -R 10001:10001 /app

ENV HOME=/app \
    HF_HOME=/app/cache/huggingface

COPY --from=builder /out/bin/total-recall /usr/local/bin/app
COPY data/ ./data/

USER 10001:10001
ENTRYPOINT ["/usr/local/bin/app"]