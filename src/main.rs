//! demo-app: a tiny web service for learning CI/CD.
//!
//! Endpoints
//!   GET /hello         -> greeting + app version (so you can see each deploy change)
//!   GET /api1          -> "This is a new API 1"
//!   GET /whoami        -> which pod answered (shows load balancing across replicas)
//!   GET /api2          -> "This is a new API 2"
//!   GET /health/live   -> liveness:  "is the process alive?"   (Kubernetes restarts the pod if this fails)
//!   GET /health/ready  -> readiness: "can it take traffic now?" (Kubernetes stops sending traffic if this fails)
//!
//! Environment variables
//!   PORT                port to listen on                         (default 3000)
//!   STARTUP_DELAY_SECS  fake warm-up time before becoming ready   (default 5)
//!   APP_VERSION         version shown by /hello (CI sets this)    (default: Cargo.toml version)

use std::{
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use axum::{Json, Router, extract::State, http::StatusCode, routing::get};
use serde_json::{Value, json};
use tokio::signal;
use tracing::info;

#[derive(Clone)]
struct AppState {
    /// Flips to true once warm-up is done, and back to false when shutting down.
    ready: Arc<AtomicBool>,
    version: String,
    /// Container hostname. In Kubernetes this is the pod name.
    hostname: String,
}

/// Kubernetes sets each container's hostname to its pod name.
fn read_hostname() -> String {
    std::env::var("HOSTNAME")
        .ok()
        .filter(|h| !h.is_empty())
        .or_else(|| {
            std::fs::read_to_string("/etc/hostname")
                .ok()
                .map(|h| h.trim().to_string())
        })
        .unwrap_or_else(|| "unknown".to_string())
}

fn app(state: AppState) -> Router {
    Router::new()
        .route("/hello", get(hello))
        .route("/api1", get(api1))
        .route("/whoami", get(whoami))
        .route("/api2", get(api2))
        .route("/health/live", get(liveness))
        .route("/health/ready", get(readiness))
        .with_state(state)
}

async fn hello(State(state): State<AppState>) -> Json<Value> {
    Json(json!({
        "message": "Hello, World!",
        "version": state.version,
    }))
}

async fn api1() -> Json<Value> {
    Json(json!({ "message": "This is a new API 1" }))
}

async fn api2() -> Json<Value> {
    Json(json!({ "message": "This is a new API 2" }))
}

/// Says which pod handled the request. Call it in a loop to see traffic spread across replicas.
async fn whoami(State(state): State<AppState>) -> Json<Value> {
    Json(json!({
        "pod": state.hostname,
        "version": state.version,
    }))
}

/// Liveness: if the process can answer at all, it is alive.
async fn liveness() -> Json<Value> {
    Json(json!({ "status": "alive" }))
}

/// Readiness: only OK once warm-up has finished and we are not shutting down.
async fn readiness(State(state): State<AppState>) -> (StatusCode, Json<Value>) {
    if state.ready.load(Ordering::SeqCst) {
        (StatusCode::OK, Json(json!({ "status": "ready" })))
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({ "status": "not ready" })),
        )
    }
}

fn env_or<T: std::str::FromStr>(key: &str, default: T) -> T {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt().with_target(false).init();

    let port: u16 = env_or("PORT", 3000);
    let startup_delay: u64 = env_or("STARTUP_DELAY_SECS", 5);
    let version =
        std::env::var("APP_VERSION").unwrap_or_else(|_| env!("CARGO_PKG_VERSION").to_string());

    let state = AppState {
        ready: Arc::new(AtomicBool::new(false)),
        version: version.clone(),
        hostname: read_hostname(),
    };

    // Simulate warm-up work (loading config, connecting to a DB, ...).
    let ready = state.ready.clone();
    tokio::spawn(async move {
        info!("warming up for {startup_delay}s (readiness = 503 until done)");
        tokio::time::sleep(Duration::from_secs(startup_delay)).await;
        ready.store(true, Ordering::SeqCst);
        info!("ready to receive traffic");
    });

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("failed to bind port");
    info!("demo-app v{version} listening on http://{addr}");

    axum::serve(listener, app(state.clone()))
        .with_graceful_shutdown(shutdown_signal(state.ready))
        .await
        .expect("server error");

    info!("shut down cleanly");
}

/// Waits for Ctrl+C or SIGTERM (what Kubernetes sends), then marks the app not-ready
/// so no new traffic is routed here while in-flight requests finish.
async fn shutdown_signal(ready: Arc<AtomicBool>) {
    let ctrl_c = async {
        signal::ctrl_c().await.expect("failed to listen for Ctrl+C");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("failed to listen for SIGTERM")
            .recv()
            .await;
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }

    ready.store(false, Ordering::SeqCst);
    info!("shutdown signal received, draining connections");
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use http_body_util::BodyExt;
    use tower::ServiceExt; // for `oneshot`

    fn test_state(ready: bool) -> AppState {
        AppState {
            ready: Arc::new(AtomicBool::new(ready)),
            version: "test".into(),
            hostname: "demo-app-abc12".into(),
        }
    }

    async fn get(state: AppState, uri: &str) -> (StatusCode, Value) {
        let res = app(state)
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn hello_returns_greeting_and_version() {
        let (status, body) = get(test_state(true), "/hello").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["message"], "Hello, World!");
        assert_eq!(body["version"], "test");
    }

    #[tokio::test]
    async fn api1_returns_its_message() {
        let (status, body) = get(test_state(true), "/api1").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["message"], "This is a new API 1");
    }

    #[tokio::test]
    async fn api2_returns_its_message() {
        let (status, body) = get(test_state(true), "/api2").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["message"], "This is a new API 2");
    }

    #[tokio::test]
    async fn whoami_returns_pod_name_and_version() {
        let (status, body) = get(test_state(true), "/whoami").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["pod"], "demo-app-abc12");
        assert_eq!(body["version"], "test");
    }

    #[tokio::test]
    async fn liveness_is_ok_even_before_ready() {
        let (status, body) = get(test_state(false), "/health/live").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "alive");
    }

    #[tokio::test]
    async fn readiness_is_503_while_warming_up() {
        let (status, body) = get(test_state(false), "/health/ready").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(body["status"], "not ready");
    }

    #[tokio::test]
    async fn readiness_is_ok_once_ready() {
        let (status, body) = get(test_state(true), "/health/ready").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["status"], "ready");
    }

    #[tokio::test]
    async fn unknown_route_is_404() {
        let res = app(test_state(true))
            .oneshot(Request::get("/nope").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::NOT_FOUND);
    }
}
