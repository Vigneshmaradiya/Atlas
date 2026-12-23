//! Atlas load generator. Signs in N virtual users of one tenant, then each runs a weighted mix of ERP actions
//! with think time. Latency is measured per request (send to full body). Each user keeps a fixed schedule: the next action
//! is due `think` after the previous one was DUE (not finished), so a slow server cannot quietly lower the offered load;
//! how late actions start is reported as "schedule lag". See tools/loadtest/README.md.
mod stats;
use serde_json::{json, Value};
use stats::{pick, Hist, Rng};
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

struct Cfg {
    base: String,
    users: usize,
    duration: u64,
    warmup: u64,
    ramp: u64,
    think_ms: u64,
    out: String,
    prefix: String,
    password: String,
    label: String,
}

fn cfg() -> Cfg {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let get = |k: &str, d: &str| {
        a.iter()
            .position(|x| x == k)
            .and_then(|i| a.get(i + 1))
            .cloned()
            .unwrap_or(d.into())
    };
    if a.iter().any(|x| x == "--help") {
        println!("atlas-loadtest --base URL --users N --duration S --warmup S --ramp S --think-ms MS --out DIR --label TEXT\n  users sign in as <prefix>0001@acme.test.. (--prefix lt, --password alice-dev); see tools/loadtest/README.md");
        std::process::exit(0);
    }
    let n = |k: &str, d: &str| {
        get(k, d)
            .parse::<u64>()
            .unwrap_or_else(|_| panic!("{k} must be a number"))
    };
    Cfg {
        base: get("--base", "http://127.0.0.1:3300"),
        users: n("--users", "10") as usize,
        duration: n("--duration", "60"),
        warmup: n("--warmup", "10"),
        ramp: n("--ramp", "10"),
        think_ms: n("--think-ms", "5000"),
        out: get("--out", "loadtest-out"),
        prefix: get("--prefix", "lt"),
        password: get("--password", "alice-dev"),
        label: get("--label", ""),
    }
}

const ACTIONS: &[(&str, u32)] = &[
    ("home", 12),
    ("po_list", 20),
    ("po_open", 12),
    ("po_flow", 6),
    ("stock_list", 8),
    ("stock_ledger", 8),
    ("sales_flow", 5),
    ("report", 5),
    ("search", 10),
    ("notifications", 14),
];

#[derive(Default)]
struct Ep {
    h: Hist,
    errors: u64,
    read: bool,
}

struct Shared {
    c: reqwest::Client,
    cfg: Cfg,
    sessions: Vec<Session>,
    suppliers: Vec<String>,
    products: Vec<String>,
    warehouses: Vec<String>,
    customers: Vec<String>,
    t0: Instant, // start of the measured window
    stats: std::sync::Mutex<BTreeMap<&'static str, Ep>>,
    lag: std::sync::Mutex<Hist>,
    errs: std::sync::Mutex<Vec<String>>,
    codes: std::sync::Mutex<BTreeMap<String, u64>>,
}

struct Session {
    email: String,
    tok: Mutex<(String, Instant)>,
}

async fn login(c: &reqwest::Client, base: &str, email: &str, pw: &str) -> Result<String, String> {
    let r = c
        .post(format!("{base}/auth/login"))
        .json(&json!({"email": email, "password": pw}))
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let st = r.status();
    let v: Value = r.json().await.map_err(|e| e.to_string())?;
    v["access_token"]
        .as_str()
        .map(String::from)
        .ok_or_else(|| format!("login {email}: {st} {v}"))
}

impl Shared {
    async fn bearer(&self, i: usize) -> String {
        let s = &self.sessions[i];
        let mut g = s.tok.lock().await;
        if g.1.elapsed() > Duration::from_secs(12 * 60) {
            // tokens last 15 minutes
            let st = Instant::now();
            if let Ok(t) = login(&self.c, &self.cfg.base, &s.email, &self.cfg.password).await {
                *g = (t, Instant::now());
            }
            self.rec("login", false, st.elapsed(), 200, None);
        }
        g.0.clone()
    }

    fn rec(&self, g: &'static str, read: bool, d: Duration, code: u16, msg: Option<String>) {
        if Instant::now() < self.t0 {
            return;
        } // warm-up is not measured
        let mut m = self.stats.lock().unwrap();
        let e = m.entry(g).or_default();
        e.read = read;
        e.h.record(d);
        *self
            .codes
            .lock()
            .unwrap()
            .entry(format!("{g} {code}"))
            .or_default() += 1;
        if !(200..300).contains(&code) {
            e.errors += 1;
            let mut v = self.errs.lock().unwrap();
            if v.len() < 8 {
                v.push(format!(
                    "{g} -> {code} {}",
                    msg.unwrap_or_default()
                        .chars()
                        .take(160)
                        .collect::<String>()
                ));
            }
        }
    }

    /// One request as user `u`. Returns the JSON body on 2xx.
    async fn call(
        &self,
        u: usize,
        g: &'static str,
        post: bool,
        path: &str,
        body: Option<Value>,
        idem: Option<String>,
    ) -> Option<Value> {
        let tok = self.bearer(u).await;
        let url = format!("{}{}", self.cfg.base, path);
        let mut rb = if post {
            self.c.post(url)
        } else {
            self.c.get(url)
        }
        .bearer_auth(tok);
        if let Some(b) = body {
            rb = rb.json(&b);
        }
        if let Some(k) = idem {
            rb = rb.header("Idempotency-Key", k);
        }
        let st = Instant::now();
        let res = rb.send().await;
        let (code, text) = match res {
            Ok(r) => {
                let c = r.status().as_u16();
                (c, r.text().await.unwrap_or_default())
            }
            Err(e) => (0, e.to_string()),
        };
        let read = !post || g == "report";
        self.rec(g, read, st.elapsed(), code, Some(text.clone()));
        if (200..300).contains(&code) {
            serde_json::from_str(&text).ok()
        } else {
            None
        }
    }
}

fn id_of(v: &Value) -> Option<String> {
    v["id"]
        .as_str()
        .or_else(|| v["header"]["id"].as_str())
        .map(String::from)
}

struct User {
    i: usize,
    rng: Rng,
    recent_po: Vec<String>,
    n: u64,
    run: u128,
}

impl User {
    fn key(&mut self, what: &str) -> String {
        self.n += 1;
        format!("lt-{what}-{}-{}-{}", self.i, self.n, self.run)
    }
    fn product(&mut self, s: &Shared) -> String {
        // skewed: low indexes are hot, like real catalogues
        let n = s.products.len();
        s.products[((self.rng.unit().powi(2)) * n as f64) as usize % n].clone()
    }
    async fn act(&mut self, s: &Shared, a: &str) {
        let u = self.i;
        match a {
            "home" => {
                s.call(u, "home_summary", false, "/home/summary", None, None)
                    .await;
            }
            "po_list" => {
                let off = self.rng.below(100) * 25;
                let q = match self.rng.below(5) {
                    0 => format!("limit=25&offset={off}"),
                    1 => format!("limit=25&sort=total&dir=desc&offset={}", off / 5),
                    2 => "limit=25&status=approved".into(),
                    3 => "limit=25&sort=supplier&dir=asc".into(),
                    _ => format!("limit=25&q=PO-9{:03}", self.rng.below(1000)),
                };
                if let Some(v) = s
                    .call(
                        u,
                        "po_list",
                        false,
                        &format!("/purchase-orders?{q}"),
                        None,
                        None,
                    )
                    .await
                {
                    self.recent_po = v["items"]
                        .as_array()
                        .map(|a| a.iter().filter_map(id_of).collect())
                        .unwrap_or_default();
                }
            }
            "po_open" => {
                if self.recent_po.is_empty() {
                    return self.act_list(s).await;
                }
                let id = self.recent_po[self.rng.below(self.recent_po.len())].clone();
                s.call(
                    u,
                    "po_open",
                    false,
                    &format!("/purchase-orders/{id}"),
                    None,
                    None,
                )
                .await;
            }
            "po_flow" => self.po_flow(s).await,
            "stock_list" => {
                s.call(
                    u,
                    "stock_list",
                    false,
                    &format!(
                        "/stock/balances?limit=50&offset={}",
                        self.rng.below(10) * 50
                    ),
                    None,
                    None,
                )
                .await;
            }
            "stock_ledger" => {
                let p = self.product(s);
                s.call(
                    u,
                    "stock_ledger",
                    false,
                    &format!(
                        "/stock/ledger?product_id={p}&limit=25&offset={}",
                        self.rng.below(4) * 25
                    ),
                    None,
                    None,
                )
                .await;
            }
            "sales_flow" => {
                let (c, w) = (
                    s.customers[self.rng.below(s.customers.len())].clone(),
                    s.warehouses[self.rng.below(s.warehouses.len())].clone(),
                );
                let (p1, p2) = (
                    self.product(s),
                    s.products[self.rng.below(s.products.len())].clone(),
                );
                let lines = if p1 == p2 {
                    json!([{"product_id": p1, "quantity": "2", "unit_price": "40.00"}])
                } else {
                    json!([{"product_id": p1, "quantity": "2", "unit_price": "40.00"}, {"product_id": p2, "quantity": "1", "unit_price": "15.50"}])
                };
                let k = self.key("so");
                if let Some(v) = s
                    .call(
                        u,
                        "so_create",
                        true,
                        "/sales-orders",
                        Some(json!({"customer_id": c, "warehouse_id": w, "lines": lines})),
                        Some(k),
                    )
                    .await
                {
                    if let Some(id) = id_of(&v) {
                        s.call(
                            u,
                            "so_confirm",
                            true,
                            &format!("/sales-orders/{id}/confirm"),
                            Some(json!({})),
                            None,
                        )
                        .await;
                    }
                }
            }
            "report" => {
                let b = match self.rng.below(3) {
                    0 => {
                        json!({"dataset": "purchase_orders", "dimensions": ["month"], "measures": ["orders", "spend"], "limit": 100})
                    }
                    1 => {
                        json!({"dataset": "stock_movements", "dimensions": ["product"], "measures": ["net_quantity"], "limit": 50})
                    }
                    _ => {
                        json!({"dataset": "journal_lines", "dimensions": ["account"], "measures": ["debit", "credit"], "limit": 50})
                    }
                };
                s.call(u, "report", true, "/reports/run", Some(b), None)
                    .await;
            }
            "search" => {
                let w = ["Harbor", "PO-9", "LT-00", "Nut", "Retail", "Summit"][self.rng.below(6)];
                s.call(u, "search", false, &format!("/search?q={w}"), None, None)
                    .await;
            }
            _ => {
                s.call(
                    u,
                    "notifications",
                    false,
                    "/notifications?unread=true&limit=20",
                    None,
                    None,
                )
                .await;
            }
        }
    }
    async fn act_list(&mut self, s: &Shared) {
        Box::pin(self.act(s, "po_list")).await
    }

    /// Create a 3-line draft (with an Idempotency-Key), approve it as ANOTHER user, receive it in full.
    async fn po_flow(&mut self, s: &Shared) {
        let u = self.i;
        let (sup, wh) = (
            s.suppliers[self.rng.below(s.suppliers.len())].clone(),
            s.warehouses[self.rng.below(s.warehouses.len())].clone(),
        );
        let mut ps: Vec<String> = Vec::new();
        while ps.len() < 3 {
            let p = s.products[self.rng.below(s.products.len())].clone();
            if !ps.contains(&p) {
                ps.push(p);
            }
        }
        let lines: Vec<Value> = ps
            .iter()
            .map(|p| json!({"product_id": p, "quantity": "10", "unit_price": "12.50"}))
            .collect();
        let k = self.key("po");
        let Some(po) = s
            .call(
                u,
                "po_create",
                true,
                "/purchase-orders",
                Some(json!({"supplier_id": sup, "warehouse_id": wh, "lines": lines})),
                Some(k),
            )
            .await
        else {
            return;
        };
        let Some(id) = id_of(&po) else { return };
        let other = (u + 1) % s.sessions.len();
        if s.call(
            other,
            "po_approve",
            true,
            &format!("/purchase-orders/{id}/approve"),
            None,
            None,
        )
        .await
        .is_none()
        {
            return;
        }
        let rl: Vec<Value> = po["lines"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|l| {
                        l["id"]
                            .as_str()
                            .map(|i| json!({"purchase_order_line_id": i, "quantity": "10"}))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let k = self.key("gr");
        s.call(
            u,
            "po_receive",
            true,
            &format!("/purchase-orders/{id}/receipts"),
            Some(json!({"lines": rl})),
            Some(k),
        )
        .await;
    }
}

/// Ids of the items whose `code` starts with `prefix`: the load-test records only (LTV suppliers, LTC customers, LT warehouses),
/// so the orders the tool creates never land on a real or demo supplier, customer or warehouse of the same database.
fn ids_coded(v: &Value, prefix: &str) -> Vec<String> {
    let a = v["items"]
        .as_array()
        .or_else(|| v.as_array())
        .cloned()
        .unwrap_or_default();
    a.iter()
        .filter(|x| x["code"].as_str().is_some_and(|c| c.starts_with(prefix)))
        .filter_map(id_of)
        .collect()
}

async fn setup(s: &mut Shared) {
    let g = |p: &str| {
        let (c, u, t) = (
            s.c.clone(),
            format!("{}{p}", s.cfg.base),
            s.sessions[0].tok.try_lock().unwrap().0.clone(),
        );
        async move {
            c.get(u)
                .bearer_auth(t)
                .send()
                .await
                .unwrap()
                .json::<Value>()
                .await
                .unwrap()
        }
    };
    let prods = g("/products?limit=200&q=LT-").await;
    s.products = prods["items"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|p| p["sku"].as_str().is_some_and(|k| k.starts_with("LT-")))
                .filter_map(id_of)
                .collect()
        })
        .unwrap_or_default();
    s.suppliers = ids_coded(&g("/suppliers?limit=200&q=LTV").await, "LTV");
    s.warehouses = ids_coded(&g("/warehouses").await, "LT");
    s.customers = ids_coded(&g("/customers?limit=200&q=LTC").await, "LTC");
    for (n, v) in [
        ("products", &s.products),
        ("suppliers", &s.suppliers),
        ("warehouses", &s.warehouses),
        ("customers", &s.customers),
    ] {
        assert!(
            !v.is_empty(),
            "no {n} found: seed first (database/seeds/loadtest.sql)"
        );
    }
}

#[tokio::main]
async fn main() {
    let cfg = cfg();
    let c = reqwest::Client::builder()
        .pool_max_idle_per_host(cfg.users + 8)
        .timeout(Duration::from_secs(60))
        .build()
        .unwrap();
    // Sign in each user once (a few at a time: password hashing is deliberately slow) and reuse the token.
    let t_login = Instant::now();
    let emails: Vec<String> = (1..=cfg.users)
        .map(|i| format!("{}{:04}@acme.test", cfg.prefix, i))
        .collect();
    let sem = Arc::new(tokio::sync::Semaphore::new(8));
    let mut hs = Vec::new();
    for e in emails.clone() {
        let (c, b, p, sem) = (
            c.clone(),
            cfg.base.clone(),
            cfg.password.clone(),
            sem.clone(),
        );
        hs.push(tokio::spawn(async move {
            let _g = sem.acquire().await.unwrap();
            login(&c, &b, &e, &p).await
        }));
    }
    let mut sessions = Vec::new();
    for (e, h) in emails.into_iter().zip(hs) {
        let t = h.await.unwrap().unwrap_or_else(|m| panic!("{m}"));
        sessions.push(Session {
            email: e,
            tok: Mutex::new((t, Instant::now())),
        });
    }
    eprintln!(
        "signed in {} users in {:.1}s",
        cfg.users,
        t_login.elapsed().as_secs_f64()
    );
    let t0 = Instant::now() + Duration::from_secs(cfg.warmup);
    let mut sh = Shared {
        c,
        cfg,
        sessions,
        suppliers: vec![],
        products: vec![],
        warehouses: vec![],
        customers: vec![],
        t0,
        stats: Default::default(),
        lag: Default::default(),
        errs: Default::default(),
        codes: Default::default(),
    };
    setup(&mut sh).await;
    sh.t0 = Instant::now() + Duration::from_secs(sh.cfg.warmup);
    let end = sh.t0 + Duration::from_secs(sh.cfg.duration);
    let (think, users, ramp) = (sh.cfg.think_ms, sh.cfg.users, sh.cfg.ramp);
    let sh = Arc::new(sh);
    let weights: Vec<u32> = ACTIONS.iter().map(|a| a.1).collect();
    let mut tasks = Vec::new();
    for i in 0..users {
        let sh = sh.clone();
        let w = weights.clone();
        tasks.push(tokio::spawn(async move {
            let mut u = User {
                i,
                rng: Rng(0x9E3779B97F4A7C15 ^ ((i as u64 + 1) * 0x1234567)),
                recent_po: vec![],
                n: 0,
                run: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
            };
            // Ramp: users start spread over `ramp` seconds, from the beginning of warm-up.
            let mut due =
                Instant::now() + Duration::from_millis(ramp * 1000 * i as u64 / users as u64);
            while due < end {
                tokio::time::sleep_until(due.into()).await;
                let lag = Instant::now().saturating_duration_since(due);
                if Instant::now() >= sh.t0 {
                    sh.lag.lock().unwrap().record(lag);
                }
                let a = ACTIONS[pick(&w, &mut u.rng)].0;
                u.act(&sh, a).await;
                // think time: uniform 0.5x to 1.5x of the mean, counted from when the action was due
                due += Duration::from_millis((think as f64 * (0.5 + u.rng.unit())) as u64);
            }
        }));
    }
    for t in tasks {
        t.await.unwrap();
    }
    report(&sh);
}

fn report(s: &Shared) {
    let secs = s.cfg.duration as f64;
    let m = s.stats.lock().unwrap();
    let (mut all, mut reads) = (Hist::default(), Hist::default());
    let (mut total, mut errs) = (0u64, 0u64);
    let mut eps = Vec::new();
    for (g, e) in m.iter() {
        all.merge(&e.h);
        if e.read {
            reads.merge(&e.h);
        }
        total += e.h.count;
        errs += e.errors;
        eps.push(json!({"group": g, "read": e.read, "count": e.h.count, "errors": e.errors, "rps": e.h.count as f64 / secs,
            "p50_ms": r1(e.h.pct_ms(50.0)), "p95_ms": r1(e.h.pct_ms(95.0)), "p99_ms": r1(e.h.pct_ms(99.0)), "max_ms": r1(e.h.max_us as f64 / 1000.0)}));
    }
    let lag = s.lag.lock().unwrap();
    let err_rate = if total > 0 {
        errs as f64 / total as f64
    } else {
        0.0
    };
    let p95r = reads.pct_ms(95.0);
    let pass = p95r <= 1000.0 && err_rate <= 0.01;
    let v = json!({"label": s.cfg.label, "users": s.cfg.users, "duration_s": s.cfg.duration, "warmup_s": s.cfg.warmup, "ramp_s": s.cfg.ramp, "think_ms_mean": s.cfg.think_ms,
        "requests": total, "errors": errs, "error_rate": err_rate, "rps": total as f64 / secs,
        "all_p50_ms": r1(all.pct_ms(50.0)), "all_p95_ms": r1(all.pct_ms(95.0)), "all_p99_ms": r1(all.pct_ms(99.0)),
        "reads_p95_ms": r1(p95r), "reads_p99_ms": r1(reads.pct_ms(99.0)),
        "schedule_lag_p95_ms": r1(lag.pct_ms(95.0)), "schedule_lag_max_ms": r1(lag.max_us as f64 / 1000.0),
        "pass": pass, "endpoints": eps, "status_codes": *s.codes.lock().unwrap(), "error_samples": *s.errs.lock().unwrap()});
    std::fs::create_dir_all(&s.cfg.out).unwrap();
    std::fs::write(
        format!("{}/summary.json", s.cfg.out),
        serde_json::to_string_pretty(&v).unwrap(),
    )
    .unwrap();
    let mut md = format!("# Load test {}\n\n{} users, {} s measured after {} s warm-up, {} s ramp, think time mean {} ms.\n\n", s.cfg.label, s.cfg.users, s.cfg.duration, s.cfg.warmup, s.cfg.ramp, s.cfg.think_ms);
    md += &format!("Requests {total}, errors {errs} ({:.2}%), {:.1} req/s. All: p50 {:.0} / p95 {:.0} / p99 {:.0} ms. Reads p95 {:.0} ms. Schedule lag p95 {:.0} ms, max {:.0} ms. Result: **{}** (reads p95 <= 1000 ms and errors <= 1%).\n\n",
        err_rate * 100.0, total as f64 / secs, all.pct_ms(50.0), all.pct_ms(95.0), all.pct_ms(99.0), p95r, lag.pct_ms(95.0), lag.max_us as f64 / 1000.0, if pass { "PASS" } else { "FAIL" });
    md += "| group | count | errors | req/s | p50 ms | p95 ms | p99 ms | max ms |\n|---|---|---|---|---|---|---|---|\n";
    for e in &eps {
        md += &format!(
            "| {} | {} | {} | {:.2} | {} | {} | {} | {} |\n",
            e["group"].as_str().unwrap(),
            e["count"],
            e["errors"],
            e["rps"].as_f64().unwrap(),
            e["p50_ms"],
            e["p95_ms"],
            e["p99_ms"],
            e["max_ms"]
        );
    }
    if let Some(a) = v["error_samples"].as_array() {
        for x in a {
            md += &format!("\n- error sample: {x}");
        }
    }
    std::fs::write(format!("{}/summary.md", s.cfg.out), &md).unwrap();
    println!("{md}");
}
fn r1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}
