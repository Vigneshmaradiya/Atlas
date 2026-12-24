//! Operational hardening around the router (ADR 0024): request timeout, body limit, compression, security headers,
//! per-tenant rate limit, request metrics, graceful shutdown and log format. `layers` wraps a router in one call,
//! so tests can wrap a dummy router without an `AppState`.
use atlas_errors::ApiError;
use axum::{
    extract::{DefaultBodyLimit, MatchedPath, Request, State},
    http::{header, HeaderName, HeaderValue},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    Extension, Router,
};
use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write as _,
    future::Future,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, LazyLock, Mutex,
    },
    time::{Duration, Instant},
};
use tower_http::compression::CompressionLayer;
use uuid::Uuid;

fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default)
}

/// Settings read once at start. Every value has a safe default; see `docs/operations/runbook.md`.
pub struct Settings {
    /// `None` turns the timeout off (`ATLAS_REQUEST_TIMEOUT_SECS=0`).
    pub request_timeout: Option<Duration>,
    pub max_body_bytes: usize,
    /// Send `Strict-Transport-Security`: only when the public address is https.
    pub hsts: bool,
    /// Bearer token for `/metrics`; `None` disables the endpoint.
    pub metrics_token: Option<String>,
    /// Requests per minute per tenant; 0 turns the limit off.
    pub rate_per_min: u32,
}

impl Settings {
    pub fn from_env() -> Self {
        let secs = env_u64("ATLAS_REQUEST_TIMEOUT_SECS", 30);
        Self {
            request_timeout: (secs > 0).then(|| Duration::from_secs(secs)),
            max_body_bytes: env_u64("ATLAS_MAX_BODY_BYTES", 2 * 1024 * 1024) as usize,
            hsts: std::env::var("ATLAS_PUBLIC_URL").is_ok_and(|u| u.starts_with("https://")),
            metrics_token: std::env::var("ATLAS_METRICS_TOKEN")
                .ok()
                .filter(|t| !t.trim().is_empty()),
            rate_per_min: env_u64("ATLAS_RATE_LIMIT_PER_MIN", 6000) as u32,
        }
    }
}

/// Paths that legitimately run long: an import is one big transaction, an export streams a lot, the AI call has its own
/// timeout. They skip the request timeout (and imports also lift the statement timeout).
const NO_TIMEOUT: [&str; 3] = ["/imports", "/exports", "/ai/"];

/// Wraps `router` with every layer, outermost last: compression, metrics, security headers, then (inside) the
/// extensions handlers read, the body limit and the timeout.
pub fn layers(router: Router, settings: Settings) -> Router {
    let limiter = Arc::new(RateLimiter::new(settings.rate_per_min));
    let max_body = settings.max_body_bytes;
    let settings = Arc::new(settings);
    crate::with_request_id(router.layer(middleware::from_fn_with_state(settings.clone(), timeout)))
        .layer(DefaultBodyLimit::max(max_body))
        .layer(Extension(limiter))
        .layer(Extension(settings.clone()))
        .layer(middleware::from_fn_with_state(
            settings.clone(),
            security_headers,
        ))
        .layer(middleware::from_fn(track))
        .layer(CompressionLayer::new())
}

/// Cuts a request off after the timeout and answers with the standard error body (tower-http's own layer sends an empty
/// body). Dropping the handler rolls its transaction back.
async fn timeout(State(s): State<Arc<Settings>>, req: Request, next: Next) -> Response {
    let Some(limit) = s.request_timeout else {
        return next.run(req).await;
    };
    if NO_TIMEOUT.iter().any(|p| req.uri().path().starts_with(p)) {
        return next.run(req).await;
    }
    let path = req.uri().path().to_owned();
    match tokio::time::timeout(limit, next.run(req)).await {
        Ok(res) => res,
        Err(_) => {
            tracing::warn!(%path, secs = limit.as_secs(), "request timed out");
            ApiError::Unavailable("the request took too long; try again".into()).into_response()
        }
    }
}

/// Headers every API response gets. `Cache-Control: no-store` only when the handler set none (the logo is cacheable).
async fn security_headers(State(s): State<Arc<Settings>>, req: Request, next: Next) -> Response {
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(
        HeaderName::from_static("x-frame-options"),
        HeaderValue::from_static("DENY"),
    );
    if s.hsts {
        h.insert(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=31536000"),
        );
    }
    if !h.contains_key(header::CACHE_CONTROL) {
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    res
}

/// Counts the request and times it, labelled by the route template (`/purchase-orders/{id}`), never the raw path.
async fn track(req: Request, next: Next) -> Response {
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map_or_else(|| "unmatched".to_owned(), |m| m.as_str().to_owned());
    let method = req.method().to_string();
    let start = Instant::now();
    let res = next.run(req).await;
    metrics().observe(
        &route,
        &method,
        res.status().as_u16(),
        start.elapsed().as_secs_f64(),
    );
    res
}

// ---- rate limit ----

/// Token bucket per tenant: holds up to one minute's allowance, refills continuously. In memory, so per API instance.
pub struct RateLimiter {
    per_min: u32,
    buckets: Mutex<HashMap<Uuid, (f64, Instant)>>,
}

impl RateLimiter {
    pub fn new(per_min: u32) -> Self {
        Self {
            per_min,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Takes one token for `tenant`, or says how many seconds until one is available.
    pub fn check_at(&self, tenant: Uuid, now: Instant) -> Result<(), u64> {
        if self.per_min == 0 {
            return Ok(());
        }
        let cap = f64::from(self.per_min);
        let rate = cap / 60.0;
        let mut b = self.buckets.lock().expect("limiter lock");
        // shortcut: idle tenants are dropped only when the map grows; a few thousand tenants cost nothing.
        if b.len() > 10_000 {
            b.retain(|_, (_, at)| now.duration_since(*at) < Duration::from_secs(120));
        }
        let (tokens, at) = b.entry(tenant).or_insert((cap, now));
        *tokens = (*tokens + now.saturating_duration_since(*at).as_secs_f64() * rate).min(cap);
        *at = now;
        if *tokens >= 1.0 {
            *tokens -= 1.0;
            Ok(())
        } else {
            Err(((1.0 - *tokens) / rate).ceil() as u64)
        }
    }

    /// `check_at(now)`, counted in the metrics and shaped as the API error.
    pub fn check(&self, tenant: Uuid) -> Result<(), ApiError> {
        self.check_at(tenant, Instant::now()).map_err(|secs| {
            metrics().rate_limited.fetch_add(1, Ordering::Relaxed);
            ApiError::RateLimited(secs)
        })
    }
}

// ---- metrics (Prometheus text format, hand-written) ----

const BUCKETS: [f64; 11] = [
    0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0,
];

#[derive(Default)]
struct Hist {
    /// Per bucket, not cumulative; the last slot is `+Inf`.
    counts: [u64; BUCKETS.len() + 1],
    sum: f64,
    count: u64,
}

#[derive(Default)]
pub struct Metrics {
    requests: Mutex<BTreeMap<(String, String, u16), u64>>,
    durations: Mutex<BTreeMap<(String, String), Hist>>,
    pub idempotency_replays: AtomicU64,
    pub rate_limited: AtomicU64,
}

static METRICS: LazyLock<Metrics> = LazyLock::new(Metrics::default);

/// The process-wide metrics; counters reset on restart, as Prometheus expects.
pub fn metrics() -> &'static Metrics {
    &METRICS
}

fn label(v: &str) -> String {
    v.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

impl Metrics {
    pub fn observe(&self, route: &str, method: &str, status: u16, secs: f64) {
        *self
            .requests
            .lock()
            .expect("metrics lock")
            .entry((route.to_owned(), method.to_owned(), status))
            .or_default() += 1;
        let mut d = self.durations.lock().expect("metrics lock");
        let h = d.entry((route.to_owned(), method.to_owned())).or_default();
        let slot = BUCKETS
            .iter()
            .position(|b| secs <= *b)
            .unwrap_or(BUCKETS.len());
        h.counts[slot] += 1;
        h.sum += secs;
        h.count += 1;
    }

    /// The scrape body. The gauges come from the caller because they need the pool and the database.
    pub fn render(
        &self,
        pool_idle: u32,
        pool_active: u32,
        pool_max: u32,
        outbox_pending: i64,
    ) -> String {
        let mut o = String::new();
        o.push_str("# HELP http_requests_total Requests by route template, method and status.\n# TYPE http_requests_total counter\n");
        for ((route, method, status), n) in self.requests.lock().expect("metrics lock").iter() {
            let _ = writeln!(
                o,
                "http_requests_total{{route=\"{}\",method=\"{method}\",status=\"{status}\"}} {n}",
                label(route)
            );
        }
        o.push_str("# HELP http_request_duration_seconds Request duration by route template.\n# TYPE http_request_duration_seconds histogram\n");
        for ((route, method), h) in self.durations.lock().expect("metrics lock").iter() {
            let (route, mut cum) = (label(route), 0);
            for (i, le) in BUCKETS.iter().enumerate() {
                cum += h.counts[i];
                let _ = writeln!(o, "http_request_duration_seconds_bucket{{route=\"{route}\",method=\"{method}\",le=\"{le}\"}} {cum}");
            }
            let _ = writeln!(o, "http_request_duration_seconds_bucket{{route=\"{route}\",method=\"{method}\",le=\"+Inf\"}} {}", h.count);
            let _ = writeln!(
                o,
                "http_request_duration_seconds_sum{{route=\"{route}\",method=\"{method}\"}} {}",
                h.sum
            );
            let _ = writeln!(
                o,
                "http_request_duration_seconds_count{{route=\"{route}\",method=\"{method}\"}} {}",
                h.count
            );
        }
        let _ = write!(
            o,
            "# HELP db_pool_connections Database pool connections by state.\n# TYPE db_pool_connections gauge\n\
             db_pool_connections{{state=\"idle\"}} {pool_idle}\ndb_pool_connections{{state=\"active\"}} {pool_active}\ndb_pool_connections{{state=\"max\"}} {pool_max}\n\
             # HELP outbox_pending Outbox events not yet published (excluding dead ones).\n# TYPE outbox_pending gauge\noutbox_pending {outbox_pending}\n\
             # HELP idempotency_replays_total Requests answered from a stored Idempotency-Key response.\n# TYPE idempotency_replays_total counter\nidempotency_replays_total {}\n\
             # HELP rate_limited_total Requests refused by the per-tenant rate limit.\n# TYPE rate_limited_total counter\nrate_limited_total {}\n",
            self.idempotency_replays.load(Ordering::Relaxed),
            self.rate_limited.load(Ordering::Relaxed),
        );
        o
    }
}

/// Constant-time token comparison, so a scrape token cannot be guessed byte by byte from timing.
pub fn token_matches(given: &str, expected: &str) -> bool {
    let (a, b) = (given.as_bytes(), expected.as_bytes());
    let mut diff = a.len() ^ b.len();
    for i in 0..a.len().max(b.len()) {
        diff |= usize::from(a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0));
    }
    diff == 0
}

// ---- process: logging and shutdown ----

/// `ATLAS_LOG_FORMAT=json` gives one JSON object per line; anything else the readable format.
pub fn init_logging() {
    if std::env::var("ATLAS_LOG_FORMAT").as_deref() == Ok("json") {
        tracing_subscriber::fmt().json().init();
    } else {
        tracing_subscriber::fmt().init();
    }
}

/// Resolves on SIGTERM (what `docker stop` and Kubernetes send) or Ctrl-C.
pub async fn shutdown_signal() {
    let mut term =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal");
    tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = term.recv() => {} }
}

/// Serves until `stop` resolves, then lets in-flight requests finish for at most `grace`, then returns anyway.
pub async fn serve(
    listener: tokio::net::TcpListener,
    app: Router,
    stop: impl Future<Output = ()> + Send + 'static,
    grace: Duration,
) -> std::io::Result<()> {
    let (tx, mut rx) = tokio::sync::watch::channel(false);
    let mut stopper = rx.clone();
    tokio::spawn(async move {
        stop.await;
        let _ = tx.send(true);
    });
    let server = axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        let _ = stopper.wait_for(|v| *v).await;
        tracing::info!("shutting down: draining requests");
    });
    tokio::select! {
        r = server => r,
        _ = async { let _ = rx.wait_for(|v| *v).await; tokio::time::sleep(grace).await } => {
            tracing::warn!(secs = grace.as_secs(), "drain deadline passed; exiting with requests still open");
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::StatusCode, routing::get};
    use tower::ServiceExt;

    fn settings() -> Settings {
        Settings {
            request_timeout: Some(Duration::from_millis(50)),
            max_body_bytes: 16,
            hsts: false,
            metrics_token: None,
            rate_per_min: 600,
        }
    }

    fn app(s: Settings) -> Router {
        layers(
            Router::new()
                .route("/fast/{id}", get(|| async { "ok" }))
                .route(
                    "/slow",
                    get(|| async {
                        tokio::time::sleep(Duration::from_millis(500)).await;
                        "late"
                    }),
                )
                .route(
                    "/imports/x",
                    get(|| async {
                        tokio::time::sleep(Duration::from_millis(120)).await;
                        "long import"
                    }),
                )
                .route(
                    "/api-json",
                    axum::routing::post(
                        |crate::extract::ApiJson(_): crate::extract::ApiJson<serde_json::Value>| async { "ok" },
                    ),
                )
                .route(
                    "/idem-json",
                    axum::routing::post(
                        |crate::idempotency::IdemJson(_, _): crate::idempotency::IdemJson<serde_json::Value>| async { "ok" },
                    ),
                )
                .route(
                    "/echo",
                    axum::routing::post(|b: axum::body::Bytes| async move { b.len().to_string() }),
                )
                .route("/big", get(|| async { "x".repeat(4000) })),
            s,
        )
    }

    async fn body(res: Response) -> String {
        String::from_utf8(
            axum::body::to_bytes(res.into_body(), 1 << 20)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn timeout_answers_with_the_error_json_and_exempts_imports() {
        let res = app(settings())
            .oneshot(Request::get("/slow").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert!(body(res).await.contains(r#""code":"unavailable""#));
        let res = app(settings())
            .oneshot(Request::get("/imports/x").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(body(res).await, "long import");
    }

    #[tokio::test]
    async fn body_over_the_limit_is_413() {
        let res = app(settings())
            .oneshot(
                Request::post("/echo")
                    .body(Body::from(vec![b'a'; 64]))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::PAYLOAD_TOO_LARGE);
        // The API's own extractors answer with the standard error JSON, not axum's plain text.
        let big = format!(r#"{{"x":"{}"}}"#, "a".repeat(64));
        for path in ["/api-json", "/idem-json"] {
            let res = app(settings())
                .oneshot(
                    Request::post(path)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(big.clone()))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::PAYLOAD_TOO_LARGE, "{path}");
            assert!(body(res).await.contains(r#""code":"payload_too_large""#));
        }
        let res = app(settings())
            .oneshot(Request::post("/echo").body(Body::from("small")).unwrap())
            .await
            .unwrap();
        assert_eq!(body(res).await, "5");
    }

    #[tokio::test]
    async fn compresses_when_asked_and_sets_security_headers() {
        let res = app(settings())
            .oneshot(
                Request::get("/big")
                    .header(header::ACCEPT_ENCODING, "gzip")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.headers()[header::CONTENT_ENCODING], "gzip");
        assert_eq!(res.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(res.headers()[header::CACHE_CONTROL], "no-store");
        assert!(res
            .headers()
            .get(header::STRICT_TRANSPORT_SECURITY)
            .is_none());
        let mut s = settings();
        s.hsts = true;
        let res = app(s)
            .oneshot(Request::get("/big").body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert!(res
            .headers()
            .contains_key(header::STRICT_TRANSPORT_SECURITY));
    }

    #[test]
    fn bucket_allows_a_burst_then_refills() {
        let rl = RateLimiter::new(60); // 1 per second, burst 60
        let (t, now) = (Uuid::new_v4(), Instant::now());
        for _ in 0..60 {
            assert!(rl.check_at(t, now).is_ok());
        }
        assert_eq!(rl.check_at(t, now), Err(1));
        // Another tenant has its own bucket.
        assert!(rl.check_at(Uuid::new_v4(), now).is_ok());
        assert!(rl.check_at(t, now + Duration::from_secs(1)).is_ok());
        assert!(rl.check_at(t, now + Duration::from_secs(1)).is_err());
        // Off.
        assert!(RateLimiter::new(0).check_at(t, now).is_ok());
    }

    #[tokio::test]
    async fn metrics_use_route_templates_not_raw_paths() {
        let a = app(settings());
        for id in ["1", "2", "3"] {
            a.clone()
                .oneshot(
                    Request::get(format!("/fast/{id}"))
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
        }
        a.oneshot(Request::get("/nope").body(Body::empty()).unwrap())
            .await
            .unwrap();
        let text = metrics().render(1, 2, 10, 7);
        assert!(
            text.contains(r#"http_requests_total{route="/fast/{id}",method="GET",status="200"}"#)
        );
        assert!(!text.contains("/fast/1"));
        assert!(text.contains(r#"route="unmatched",method="GET",status="404""#));
        assert!(text.contains(
            r#"http_request_duration_seconds_bucket{route="/fast/{id}",method="GET",le="+Inf"}"#
        ));
        assert!(text.contains("db_pool_connections{state=\"active\"} 2\n"));
        assert!(text.contains("outbox_pending 7\n"));
        assert!(text.contains("idempotency_replays_total "));
        assert!(text.contains("rate_limited_total "));
    }

    #[test]
    fn histogram_buckets_are_cumulative() {
        let m = Metrics::default();
        m.observe("/r", "GET", 200, 0.004);
        m.observe("/r", "GET", 200, 0.3);
        m.observe("/r", "GET", 200, 99.0);
        let t = m.render(0, 0, 0, 0);
        assert!(t.contains("le=\"0.005\"} 1\n"));
        assert!(t.contains("le=\"0.5\"} 2\n"));
        assert!(t.contains("le=\"+Inf\"} 3\n"));
    }

    #[test]
    fn token_comparison() {
        assert!(token_matches("abc", "abc"));
        assert!(!token_matches("abc", "abd"));
        assert!(!token_matches("abc", "abcd"));
        assert!(!token_matches("", "abc"));
    }

    #[tokio::test]
    async fn shutdown_lets_an_inflight_request_finish() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = Router::new().route(
            "/slow",
            get(|| async {
                tokio::time::sleep(Duration::from_millis(300)).await;
                "finished"
            }),
        );
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
        let server = tokio::spawn(serve(
            listener,
            router,
            async move {
                let _ = stop_rx.await;
            },
            Duration::from_secs(5),
        ));
        let mut conn = tokio::net::TcpStream::connect(addr).await.unwrap();
        conn.write_all(b"GET /slow HTTP/1.1\r\nhost: x\r\nconnection: close\r\n\r\n")
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        stop_tx.send(()).unwrap(); // stop arrives while the request is in flight
        let mut out = String::new();
        conn.read_to_string(&mut out).await.unwrap();
        assert!(out.contains("200 OK") && out.ends_with("finished"), "{out}");
        server.await.unwrap().unwrap();
    }
}
