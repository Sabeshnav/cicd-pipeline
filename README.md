# demo-app

A tiny Rust (Axum) web service used to learn CI/CD with Docker, Jenkins and Argo CD.

## Endpoints

| Method | Path            | What it answers                     | Kubernetes uses it for |
|--------|-----------------|-------------------------------------|------------------------|
| GET    | `/hello`        | `{"message":"Hello, World!","version":"…"}` | — |
| GET    | `/api1`         | `{"message":"This is a new API 1"}` | — |
| GET    | `/api2`         | `{"message":"This is a new API 2"}` | — |
| GET    | `/whoami`       | `{"pod":"demo-app-…","version":"…"}`: the pod that answered | — |
| GET    | `/health/live`  | `200 {"status":"alive"}` whenever the process is running | **livenessProbe**: restart the pod if it fails |
| GET    | `/health/ready` | `503` while warming up or shutting down, `200` when ready | **readinessProbe**: send traffic only when it passes |

## Configuration

| Env var              | Default              | Meaning |
|----------------------|----------------------|---------|
| `PORT`               | `3000`               | Port to listen on |
| `STARTUP_DELAY_SECS` | `5`                  | Fake warm-up time before `/health/ready` turns 200 |
| `APP_VERSION`        | version in Cargo.toml | Shown by `/hello`; CI sets it to the git commit so each deploy is visible |

## Run locally

```bash
cargo test           # 8 unit tests
cargo run            # starts on http://localhost:3000

curl localhost:3000/hello
curl -i localhost:3000/health/live
curl -i localhost:3000/health/ready   # 503 for the first 5s, then 200
```

Press Ctrl+C to see graceful shutdown: readiness flips to not-ready, then the server drains and exits.
This is the same thing that happens when Kubernetes sends SIGTERM during a rolling update.
