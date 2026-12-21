# syntax=docker/dockerfile:1
# Multi-stage build: compile in a full Rust image, run in a minimal distroless image.

FROM rust:1-slim-bookworm AS builder
WORKDIR /src
# Cache dependencies: build a dummy binary from the manifests first.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs && echo '' > src/lib.rs \
    && cargo build --release --locked && rm -rf src
COPY src ./src
# Touch so cargo rebuilds the real sources instead of reusing the dummy.
RUN touch src/main.rs src/lib.rs && cargo build --release --locked

# Distroless "cc" has glibc + libgcc (what a default Rust binary needs), no shell, and a
# built-in non-root user (uid 65532) in the :nonroot tag.
FROM gcr.io/distroless/cc-debian12:nonroot AS runtime
COPY --from=builder /src/target/release/my-service /usr/local/bin/my-service
USER nonroot:nonroot
ENV APP_ADDR=0.0.0.0:8080
EXPOSE 8080
# The binary probes itself: no curl/wget needed in the image.
HEALTHCHECK --interval=10s --timeout=3s --start-period=5s --retries=3 \
    CMD ["/usr/local/bin/my-service", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/my-service"]
