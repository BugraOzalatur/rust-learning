# syntax=docker/dockerfile:1
# Build context: this directory (a standalone workspace with its own Cargo.lock).
#   docker build -t job-queue .

FROM rust:1-slim-bookworm AS builder
WORKDIR /src
# Dependency layer: compile all dependencies against stub sources, so source edits don't rebuild them.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs && echo '' > src/lib.rs \
    && cargo build --release --locked && rm -rf src
COPY src ./src
# Embedded at compile time by `sqlx::migrate!` and `include_str!`.
COPY migrations ./migrations
COPY openapi.json ./
RUN touch src/main.rs src/lib.rs && cargo build --release --locked

# Distroless cc: glibc + libgcc, no shell or package manager, non-root user 65532.
FROM gcr.io/distroless/cc-debian12:nonroot AS runtime
COPY --from=builder /src/target/release/jobs /usr/local/bin/jobs
USER nonroot:nonroot
ENV BIND=0.0.0.0:8080
EXPOSE 8080
# One image, two roles: `jobs api` (port 8080) and `jobs worker` (health/metrics on 9090).
# HEALTHCHECK_ADDR selects which port the self-probe hits; liveness only (a database outage must
# not mark containers unhealthy and trigger restart loops).
ENV HEALTHCHECK_ADDR=127.0.0.1:8080
EXPOSE 9090
HEALTHCHECK --interval=10s --timeout=3s --start-period=10s --retries=3 \
    CMD ["/usr/local/bin/jobs", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/jobs"]
CMD ["api"]
