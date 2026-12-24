use atlas_worker::dispatch;
use std::time::Duration;
use tokio::sync::watch;

const BATCH: u32 = 50;
// Also the number of tries an e-mail gets (atlas_email::MAX_ATTEMPTS).
const MAX_ATTEMPTS: i32 = atlas_email::MAX_ATTEMPTS;
const HEARTBEAT_EVERY: Duration = Duration::from_secs(10);
const IDLE: Duration = Duration::from_secs(2);
const SWEEP_EVERY: Duration = Duration::from_secs(3600);
const ERROR_BACKOFF: Duration = Duration::from_secs(10);

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("atlas-worker: {e}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    // ATLAS_LOG_FORMAT=json: one JSON object per line for log shippers.
    if std::env::var("ATLAS_LOG_FORMAT").as_deref() == Ok("json") {
        tracing_subscriber::fmt().json().init();
    } else {
        tracing_subscriber::fmt().init();
    }
    // No migrations here: the API owns them. The worker only needs a pool.
    let pool = atlas_database::open_checked(&atlas_database::url_from_env()?).await?;

    // On SIGTERM/Ctrl-C finish the batch in hand, then stop. A claim is one transaction, so even a hard stop
    // only means the event is delivered again.
    let (stop_tx, mut stop) = watch::channel(false);
    tokio::spawn(async move {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("signal");
        tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = term.recv() => {} }
        let _ = stop_tx.send(true);
    });

    let local = atlas_webhooks::Local::from_env();
    // A failed event waits base * 4^(n-1) seconds before try n+1 (30 s, 2 min, 8 min, 32 min), at most an hour.
    // ATLAS_OUTBOX_RETRY_SECS=0 retries on the next loop (tests).
    let base: i64 = std::env::var("ATLAS_OUTBOX_RETRY_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(30);
    let shared_demo = atlas_identity::native::shared_slug_from_env();
    tracing::info!("worker started");
    // The loop wakes every couple of seconds; the invoice sweep only needs to run about once an hour.
    let mut last_sweep: Option<std::time::Instant> = None;
    // The screens warn when mail is queued and this has not been written for 90 seconds (ADR 0041).
    let mut last_beat: Option<std::time::Instant> = None;
    while !*stop.borrow() {
        if last_beat.is_none_or(|t| t.elapsed() >= HEARTBEAT_EVERY) {
            last_beat = Some(std::time::Instant::now());
            if let Err(e) = atlas_email::heartbeat(&pool).await {
                tracing::error!(error = %e, "worker heartbeat failed");
            }
        }
        if last_sweep.is_none_or(|t| t.elapsed() >= SWEEP_EVERY) {
            last_sweep = Some(std::time::Instant::now());
            match atlas_worker::sweep_due(&pool, chrono::Utc::now().date_naive()).await {
                Ok(n) if n > 0 => tracing::info!(sent = n, "due-invoice notifications"),
                Ok(_) => {}
                Err(e) => tracing::error!(error = %e, "due-invoice sweep failed"),
            }
            match atlas_worker::fetch_rates(
                &pool,
                chrono::Utc::now().date_naive(),
                &atlas_currency::ecb::url_from_env(),
            )
            .await
            {
                Ok(n) if n > 0 => tracing::info!(organisations = n, "daily exchange rates stored"),
                Ok(_) => {}
                Err(e) => tracing::error!(error = %e, "exchange rate fetch failed"),
            }
            // Demo mode (ADR 0042): organisations past their expiry go, whole. Failures are logged by the sweep and retried next time.
            match atlas_identity::native::sweep_expired(&pool, &shared_demo).await {
                Ok(s) if !s.dropped.is_empty() => tracing::info!(
                    dropped = s.dropped.len(),
                    failed = s.failed.len(),
                    "expired demo organisations swept"
                ),
                Ok(_) => {}
                Err(e) => tracing::error!(error = %e, "expired organisation sweep failed"),
            }
            match atlas_worker::purge_idempotency(&pool).await {
                Ok(n) if n > 0 => tracing::info!(purged = n, "expired idempotency keys"),
                Ok(_) => {}
                Err(e) => tracing::error!(error = %e, "idempotency purge failed"),
            }
        }
        let wait = match atlas_reliability::drain_after(
            &pool,
            BATCH,
            MAX_ATTEMPTS,
            |n| (base * 4_i64.pow((n - 1) as u32)).min(3600),
            |e| dispatch(&pool, e),
        )
        .await
        {
            Ok(d) if d.published + d.failed > 0 => {
                tracing::info!(published = d.published, failed = d.failed, "drained");
                if d.published + d.failed >= BATCH {
                    Duration::ZERO
                } else {
                    IDLE
                }
            }
            Ok(_) => IDLE,
            Err(e) => {
                tracing::error!(error = ?e, "drain failed");
                ERROR_BACKOFF
            }
        };
        // Webhook deliveries have their own retry schedule; this just sends whatever is due.
        if let Err(e) = atlas_webhooks::send_due(&pool, local).await {
            tracing::error!(error = ?e, "webhook send failed");
        }
        tokio::select! { _ = tokio::time::sleep(wait) => {}, _ = stop.changed() => {} }
    }
    tracing::info!("worker stopped");
    Ok(())
}
