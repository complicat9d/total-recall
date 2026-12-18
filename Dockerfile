FROM rust:1.100.1-slim-trixie AS build
WORKDIR /src
RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential ca-certificates cmake libssl-dev pkg-config protobuf-compiler \
    && rm -rf /var/lib/apt/lists/*

COPY Cargo.toml Cargo.lock* build.rs* ./
COPY src/ ./src/
ARG CARGO_BUILD_JOBS=2
# ort-sys downloads and statically links the CPU runtime with default features.
RUN set -eu; \
    if [ ! -f Cargo.lock ]; then cargo generate-lockfile; fi; \
    cargo build --locked --release --jobs "$CARGO_BUILD_JOBS" --bin total-recall; \
    install -Ds -m755 target/release/total-recall /out/total-recall

FROM debian:trixie-slim
ARG ALLOW_LLM_TRANSCRIPTION=false
ENV ALLOW_LLM_TRANSCRIPTION=${ALLOW_LLM_TRANSCRIPTION} \
    HOME=/app HF_HOME=/app/cache/huggingface
RUN set -eu; \
    set -- ca-certificates libssl3t64 libstdc++6; \
    case "$ALLOW_LLM_TRANSCRIPTION" in \
        true) set -- "$@" ffmpeg ;; \
        false) ;; \
        *) echo "ALLOW_LLM_TRANSCRIPTION must be true or false" >&2; exit 2 ;; \
    esac; \
    apt-get update; \
    apt-get install -y --no-install-recommends "$@"; \
    rm -rf /var/lib/apt/lists/*; \
    install -d -o 10001 -g 10001 /app /app/cache

COPY --from=build /out/total-recall /usr/local/bin/total-recall

WORKDIR /app
COPY data/ ./data/

USER 10001:10001
RUN set -eu; \
    ldd /usr/local/bin/total-recall > /tmp/linked; \
    if grep 'not found' /tmp/linked; then exit 1; fi; \
    rm /tmp/linked
ENTRYPOINT ["/usr/local/bin/total-recall"]
