# Multi-stage build:
#   "base"    – Rust toolchain + compiled dependencies + your source
#   "test"    – runs the unit tests        (docker build --target test .)
#   "builder" – compiles the release binary
#   "runtime" – slim Debian image that only receives the compiled binary  (the default target)
# The final image ships without compilers or source code: smaller and safer.
# A plain `docker build .` skips the "test" stage, because "runtime" doesn't depend on it.

# ---------- base: toolchain + cached dependencies ----------
FROM rust:1-slim-trixie AS base
WORKDIR /app

# 1) Copy only the dependency manifests and compile deps with a placeholder main.rs.
#    Docker caches this layer, so dependencies are NOT recompiled on every
#    code change — only when Cargo.toml / Cargo.lock change.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src \
 && echo 'fn main() {}' > src/main.rs \
 && cargo build --release --locked \
 && cargo test --release --locked --no-run \
 && rm -rf src

# 2) Now copy the real source.
COPY src ./src
RUN touch src/main.rs

# ---------- test: run the unit tests (CI uses this stage) ----------
FROM base AS test
RUN cargo test --release --locked

# ---------- builder: compile the release binary ----------
FROM base AS builder
RUN cargo build --release --locked

# ---------- runtime: what actually ships ----------
FROM debian:trixie-slim AS runtime

# Run as an unprivileged user, never as root.
RUN useradd --system --uid 10001 --no-create-home appuser

COPY --from=builder /app/target/release/demo-app /usr/local/bin/demo-app

# CI passes the git commit here:  docker build --build-arg APP_VERSION=$(git rev-parse --short HEAD) .
ARG APP_VERSION=dev
ENV APP_VERSION=${APP_VERSION} \
    PORT=3000

USER 10001
EXPOSE 3000

# Liveness/readiness are checked by Kubernetes probes, so no Docker HEALTHCHECK here.
ENTRYPOINT ["/usr/local/bin/demo-app"]
