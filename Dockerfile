# syntax=docker/dockerfile:1

FROM rust:1-bookworm AS builder
WORKDIR /build

COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY templates ./templates
COPY locales ./locales

RUN cargo build --release --locked

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --create-home --uid 10001 neoforum

WORKDIR /app
COPY --from=builder /build/target/release/neo_forum /app/neo_forum
COPY static /app/static

RUN mkdir -p /data && chown -R neoforum:neoforum /app /data

USER neoforum

ENV NEOFORUM_BIND=0.0.0.0:8080
ENV NEOFORUM_DB=/data/neo_forum.db
ENV NEOFORUM_UPLOADS_DIR=/data/uploads

EXPOSE 8080
VOLUME ["/data"]

HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
    CMD curl -fsS http://127.0.0.1:8080/healthz || exit 1

CMD ["/app/neo_forum"]
