//! Breaker test for demo mode (ADR 0042): runs the real `atlas-api` binary against a throw-away database and talks plain HTTP.
//! It asserts the CORRECT behaviour and fails today. Run: `cargo test -p atlas-api --test demo_breaker` (needs DATABASE_URL).
use sqlx::PgPool;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Server {
    child: Child,
    addr: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn http(addr: &str, method: &str, path: &str, token: Option<&str>, body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let auth = token
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).unwrap();
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    let status = out
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);
    let body = out.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
    (status, body)
}

async fn start(pool: &PgPool) -> Server {
    let db: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(pool)
        .await
        .unwrap();
    let base = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let url = format!("{}/{}", base.rsplit_once('/').unwrap().0, db);
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let addr = format!("127.0.0.1:{port}");
    let key = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/platform/identity/tests/fixtures/test_key.pem"
    );
    let child = Command::new(env!("CARGO_BIN_EXE_atlas-api"))
        .env("DATABASE_URL", url)
        .env("ATLAS_API_ADDR", &addr)
        .env("ATLAS_SIGNING_KEY_FILE", key)
        .env("ATLAS_PUBLIC_URL", format!("http://{addr}"))
        .env("ATLAS_AUTO_MIGRATE", "false")
        .env("ATLAS_DEMO", "1")
        .env("ATLAS_SIGNUP", "open")
        .env("ATLAS_RATE_LIMIT_PER_MIN", "60")
        .env("RUST_LOG", "warn")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start atlas-api");
    let server = Server { child, addr };
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(30) {
        if TcpStream::connect(&server.addr).is_ok() {
            return server;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    panic!("atlas-api did not start");
}

fn token(body: &str) -> String {
    let v: serde_json::Value =
        serde_json::from_str(body).unwrap_or_else(|_| panic!("not json: {body}"));
    v["access_token"]
        .as_str()
        .unwrap_or_else(|| panic!("no token: {body}"))
        .to_owned()
}

/// Every visitor works in the ONE shared organisation, and the API allowance is per organisation (6000 a minute by default), so a
/// single visitor who loops on any endpoint uses up everybody else's allowance: the next visitor's first click answers 429.
#[sqlx::test(migrations = "../../database/migrations")]
async fn one_visitor_hammering_the_api_does_not_lock_every_other_visitor_out(pool: PgPool) {
    let t: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO tenants (name, slug) VALUES ('Demo', 'atlas-demo') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("SELECT atlas_seed_standard_roles($1)")
        .bind(t)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO companies (tenant_id, name) VALUES ($1, 'Acme Demo')")
        .bind(t)
        .execute(&pool)
        .await
        .unwrap();
    let server = start(&pool).await;
    let addr = server.addr.clone();
    let (attacker, bystander) = tokio::task::spawn_blocking(move || {
        let attacker = token(&http(&addr, "POST", "/demo/try", None, "{}").1);
        let bystander = token(&http(&addr, "POST", "/demo/try", None, "{}").1);
        for _ in 0..200 {
            http(&addr, "GET", "/me", Some(&attacker), "");
        }
        (attacker, bystander)
    })
    .await
    .unwrap();
    let _ = attacker;
    let addr = server.addr.clone();
    let (status, body) =
        tokio::task::spawn_blocking(move || http(&addr, "GET", "/me", Some(&bystander), ""))
            .await
            .unwrap();
    assert_eq!(
        status, 200,
        "a second visitor, who has done nothing, is refused because the first one used the shared allowance: {body}"
    );
}
