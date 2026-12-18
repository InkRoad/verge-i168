//! Counts traffic that leaves through a proxy and keeps per-day totals on disk.
//!
//! Polls `/connections` over HTTP instead of subscribing to the WebSocket: window close and
//! lightweight mode clear every mihomo WebSocket, and counting must continue while the window
//! is gone. The totals are an estimate; see `clash_verge_proxy_traffic` for what is missed.

use crate::{core::handle::Handle, process::AsyncHandler, utils::dirs};
use anyhow::{Context as _, Result, bail};
use chrono::Local;
use clash_verge_logging::{Type, logging};
use clash_verge_proxy_traffic::{Accountant, DailyProxyTraffic, Ledger, ProxyTrafficSummary, Route, Sample};
use parking_lot::Mutex;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::LazyLock,
    time::{Duration, Instant},
};
use tauri_plugin_mihomo::models::{ConnectionType, ProxyType};
use tokio::time::{MissedTickBehavior, timeout};

const POLL_INTERVAL: Duration = Duration::from_secs(1);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(3);
/// Bounds the bytes lost if the app dies without a final save.
const SAVE_INTERVAL: Duration = Duration::from_secs(30);
/// Outbound types change only on config reloads; unknown outbound names trigger an early refresh.
const TYPE_REFRESH_INTERVAL: Duration = Duration::from_secs(300);
const TYPE_RETRY_INTERVAL: Duration = Duration::from_secs(10);
const LEDGER_FILE: &str = "proxy-traffic.json";

struct State {
    accountant: Accountant,
    ledger: Ledger,
    /// False when the saved ledger could not be loaded; writing would destroy it.
    persisted: bool,
    dirty: bool,
    outbound_is_builtin: HashMap<String, bool>,
    types_fetched_at: Option<Instant>,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| {
    let (ledger, persisted) = load_ledger();
    Mutex::new(State {
        accountant: Accountant::default(),
        ledger,
        persisted,
        dirty: false,
        outbound_is_builtin: HashMap::new(),
        types_fetched_at: None,
    })
});

/// Serializes sampling with reset and the exit flush, so no snapshot straddles a reset.
static CYCLE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
/// Serializes writers so an older snapshot can never replace a newer one on disk.
static WRITE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn ledger_path() -> Result<PathBuf> {
    Ok(dirs::app_home_dir()?.join(LEDGER_FILE))
}

/// Returns the ledger and whether it may be written back.
fn load_ledger() -> (Ledger, bool) {
    let unavailable = |reason: String| {
        logging!(
            warn,
            Type::Core,
            "proxy traffic ledger unavailable, counting will not be saved: {reason}"
        );
        (Ledger::default(), false)
    };
    let path = match ledger_path() {
        Ok(path) => path,
        Err(error) => return unavailable(format!("{error:#}")),
    };
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return (Ledger::default(), true),
        Err(error) => return unavailable(format!("read {}: {error}", path.display())),
    };
    let error = match serde_json::from_slice(&bytes) {
        Ok(ledger) => return (ledger, true),
        Err(error) => error,
    };
    // Start over only once the old totals are safely set aside.
    let backup = path.with_extension(format!("corrupt-{}.json", Local::now().timestamp()));
    match std::fs::rename(&path, &backup) {
        Ok(()) => {
            logging!(
                warn,
                Type::Core,
                "proxy traffic ledger was unreadable ({error}); moved it to {} and started over",
                backup.display()
            );
            (Ledger::default(), true)
        }
        Err(rename_error) => unavailable(format!(
            "{} is unreadable ({error}) and could not be moved aside ({rename_error})",
            path.display()
        )),
    }
}

pub fn start() {
    LazyLock::force(&STATE);
    AsyncHandler::spawn(|| async {
        let mut ticker = tokio::time::interval(POLL_INTERVAL);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let mut last_save = Instant::now();
        loop {
            ticker.tick().await;
            {
                let _cycle = CYCLE.lock().await;
                poll(true).await;
            }
            if last_save.elapsed() >= SAVE_INTERVAL {
                save().await;
                last_save = Instant::now();
            }
        }
    });
}

/// Takes a final sample and saves; run before the core stops on quit or restart.
pub async fn flush() {
    // One budget covers waiting for a running poll and taking the final sample. Cancelling is
    // safe: a poll changes state only after its request returns, without awaiting again.
    let _ = timeout(REQUEST_TIMEOUT, async {
        let _cycle = CYCLE.lock().await;
        // Skips the type refresh so exit waits on at most one request.
        poll(false).await;
    })
    .await;
    // Outside the budget: cancelling a write would drop the dirty mark.
    save().await;
}

const fn is_builtin_type(proxy_type: &ProxyType) -> bool {
    matches!(
        proxy_type,
        ProxyType::Direct
            | ProxyType::Reject
            | ProxyType::RejectDrop
            | ProxyType::Compatible
            | ProxyType::Pass
            | ProxyType::PassRule
            | ProxyType::Dns
    )
}

async fn refresh_outbound_types(force: bool) {
    {
        let mut state = STATE.lock();
        let since_fetch = state.types_fetched_at.map(|at| at.elapsed());
        let wait = if force {
            TYPE_RETRY_INTERVAL
        } else {
            TYPE_REFRESH_INTERVAL
        };
        if since_fetch.is_some_and(|elapsed| elapsed < wait) {
            return;
        }
        state.types_fetched_at = Some(Instant::now());
    }
    let Ok(Ok(proxies)) = timeout(REQUEST_TIMEOUT, Handle::mihomo().get_proxies()).await else {
        return;
    };
    let types = proxies
        .proxies
        .iter()
        .map(|(name, proxy)| (name.clone(), is_builtin_type(&proxy.proxy_type)))
        .collect();
    STATE.lock().outbound_is_builtin = types;
}

/// Callers hold `CYCLE`.
async fn poll(refresh_types: bool) {
    // Fails while the core is stopped or restarting; the next poll retries.
    let Ok(Ok(snapshot)) = timeout(REQUEST_TIMEOUT, Handle::mihomo().get_connections()).await else {
        return;
    };
    let connections = snapshot.connections.unwrap_or_default();
    let unknown_outbound = {
        let state = STATE.lock();
        connections.iter().any(|connection| {
            connection
                .chains
                .first()
                .is_some_and(|outbound| !state.outbound_is_builtin.contains_key(outbound))
        })
    };
    if refresh_types {
        refresh_outbound_types(unknown_outbound).await;
    }

    let now = Local::now();
    let mut guard = STATE.lock();
    let state = &mut *guard;
    let types = &state.outbound_is_builtin;
    let delta = state.accountant.observe(connections.iter().map(|connection| {
        let outbound = connection.chains.first().map(String::as_str);
        let route = Route {
            inner: matches!(connection.metadata.connection_type, ConnectionType::INNER),
            outbound,
            outbound_is_builtin: outbound.and_then(|name| types.get(name).copied()),
        };
        Sample {
            id: &connection.id,
            upload: connection.upload,
            download: connection.download,
            counts: route.counts(),
        }
    }));
    if !delta.is_zero() {
        state.ledger.record(now.date_naive(), delta);
        state.dirty = true;
    }
    drop(guard);
}

pub fn summary() -> ProxyTrafficSummary {
    let state = STATE.lock();
    let mut summary = state.ledger.summary(Local::now().date_naive());
    summary.persisted = state.persisted;
    summary
}

pub fn daily() -> Vec<DailyProxyTraffic> {
    STATE.lock().ledger.daily()
}

/// Clears the totals only after the cleared ledger is on disk.
pub async fn reset() -> Result<()> {
    let _cycle = CYCLE.lock().await;
    let _write = WRITE.lock().await;
    let (persisted, mut cleared) = {
        let state = STATE.lock();
        (state.persisted, state.ledger.clone())
    };
    if !persisted {
        bail!("the saved proxy traffic totals could not be loaded; reset is disabled");
    }
    cleared.reset();
    write_file(&cleared).await?;
    let mut state = STATE.lock();
    state.ledger = cleared;
    state.dirty = false;
    // Bytes moved before the reset must not reach the new totals.
    state.accountant.rebaseline();
    drop(state);
    Ok(())
}

pub async fn save() {
    if let Err(error) = write_ledger().await {
        logging!(warn, Type::Core, "failed to save the proxy traffic ledger: {error:#}");
    }
}

async fn write_ledger() -> Result<()> {
    let _write = WRITE.lock().await;
    let ledger = {
        let mut state = STATE.lock();
        if !state.persisted || !state.dirty {
            return Ok(());
        }
        state.dirty = false;
        state.ledger.clone()
    };
    let result = write_file(&ledger).await;
    if result.is_err() {
        STATE.lock().dirty = true;
    }
    result
}

/// Callers hold `WRITE`.
async fn write_file(ledger: &Ledger) -> Result<()> {
    let path = ledger_path()?;
    let temp = path.with_extension("json.tmp");
    tokio::fs::write(&temp, serde_json::to_vec(ledger)?)
        .await
        .context("write temp file")?;
    tokio::fs::rename(&temp, &path).await.context("replace ledger file")?;
    Ok(())
}
