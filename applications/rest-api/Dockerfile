# syntax=docker/dockerfile:1
# Build context: this directory (a standalone workspace with its own Cargo.lock).
#   docker build -t rest-api .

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
COPY --from=builder /src/target/release/rest-api /usr/local/bin/rest-api
USER nonroot:nonroot
ENV BIND=0.0.0.0:8080
EXPOSE 8080
# The binary probes itself (no curl in the image). Liveness only: a database outage must not
# mark the container unhealthy and trigger restarts.
HEALTHCHECK --interval=10s --timeout=3s --start-period=10s --retries=3 \
    CMD ["/usr/local/bin/rest-api", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/rest-api"]
CMD ["serve"]
