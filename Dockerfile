FROM rust:1.100.1-slim-trixie AS chef

WORKDIR /app

RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential ca-certificates cmake libssl-dev \
    pkg-config protobuf-compiler \
    && rm -rf /var/lib/apt/lists/*

RUN cargo install cargo-chef --locked --version 0.1.78

ARG CARGO_BUILD_JOBS=2

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path /recipe.json

FROM chef AS builder
COPY --from=planner /recipe.json /recipe.json

RUN cargo chef cook --release --locked --recipe-path /recipe.json

COPY . .

RUN cargo install --path . --locked --root /out \
    && mv /out/bin/* /app-binary

FROM debian:trixie-slim AS runtime

WORKDIR /app

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates libssl3t64 libstdc++6 ffmpeg \
    && rm -rf /var/lib/apt/lists/* \
    && mkdir -p /app/cache \
    && chown -R 10001:10001 /app

ENV HOME=/app \
    HF_HOME=/app/cache/huggingface

COPY --from=builder /app-binary /usr/local/bin/app
COPY data/ ./data/

USER 10001:10001

ENTRYPOINT ["/usr/local/bin/app"]