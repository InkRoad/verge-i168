//! Alerts when the system proxy, TUN or the core fails without the user turning it off.
//!
//! The system proxy and TUN are polled against what the app last applied. Core exits are
//! reported by the code that observes them, which already tells an intentional stop apart.

use crate::{
    config::Config,
    core::{
        CoreManager,
        handle::Handle,
        manager::RunningMode,
        notify::desktop::{NotificationEvent, notify_event},
        runstate::{RUN_STATE, RunState, ServiceHealth},
        sysopt::Sysopt,
        tray::Tray,
    },
    process::AsyncHandler,
};
use clash_verge_health_alert::{Alerts, Change, Check, Problem};
use clash_verge_logging::{Type, logging_error};
use parking_lot::Mutex;
use std::{sync::LazyLock, time::Duration};
use sysproxy::{Autoproxy, Sysproxy};
use tokio::time::{MissedTickBehavior, timeout};

const CHECK_INTERVAL: Duration = Duration::from_secs(2);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(3);

static ALERTS: LazyLock<Mutex<Alerts>> = LazyLock::new(Mutex::default);

/// How the app lost a Core it was running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoreLoss {
    /// The Core process exited.
    Crashed,
    /// The Core can no longer be reached or was taken over; whether it crashed is unknown.
    Unreachable,
}

pub fn start() {
    AsyncHandler::spawn(|| async {
        let mut ticker = tokio::time::interval(CHECK_INTERVAL);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            ticker.tick().await;
            check().await;
        }
    });
}

/// The failures still unresolved, for the tray.
pub fn active() -> Vec<Problem> {
    ALERTS.lock().active().collect()
}

/// The app lost a Core it wanted running.
pub fn core_exited(loss: CoreLoss) {
    let change = ALERTS.lock().raise(Problem::Core);
    if let Some(change) = change {
        AsyncHandler::spawn(move || publish(change, loss));
    }
}

/// A Core is running again.
pub fn core_running() {
    let change = ALERTS.lock().resolve(Problem::Core);
    if let Some(change) = change {
        AsyncHandler::spawn(move || publish(change, CoreLoss::Crashed));
    }
}

/// The Service's watchdog restarted a Core that had exited, and the new one is serving.
pub fn core_restarted() {
    if Handle::global().is_exiting() {
        return;
    }
    AsyncHandler::spawn(|| notify_event(NotificationEvent::CoreRestarted));
}

const fn notification(change: Change, loss: CoreLoss) -> Option<NotificationEvent<'static>> {
    match change {
        Change::Raised(Problem::Core) if matches!(loss, CoreLoss::Unreachable) => {
            Some(NotificationEvent::CoreUnreachable)
        }
        Change::Raised(problem) => Some(NotificationEvent::HealthAlert {
            problem,
            recovered: false,
        }),
        Change::Recovered(problem) => Some(NotificationEvent::HealthAlert {
            problem,
            recovered: true,
        }),
        Change::Withdrawn(_) => None,
    }
}

async fn publish(change: Change, loss: CoreLoss) {
    if Handle::global().is_exiting() {
        return;
    }
    if let Some(event) = notification(change, loss) {
        notify_event(event).await;
    }
    let tray = Tray::global();
    let verge = Config::verge().await.data_arc();
    logging_error!(Type::Tray, tray.update_icon(&verge).await);
    logging_error!(Type::Tray, tray.update_tooltip().await);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TunCapability {
    Capable,
    /// Health is unprobed or a privileged operation is under way.
    Settling,
    /// Settled without elevation or a usable Service, so TUN cannot run.
    Incapable,
}

const fn tun_capability(state: &RunState) -> TunCapability {
    if state.tun_capable() {
        TunCapability::Capable
    } else if state.op_in_flight || matches!(state.health, ServiceHealth::Unknown) {
        TunCapability::Settling
    } else {
        TunCapability::Incapable
    }
}

/// Everything a reading depends on; a reading taken while it changed is stale.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Gate {
    system_proxy_wanted: bool,
    /// The proxy last written to the OS, `None` while a write is in progress.
    proxy_target: Option<(Sysproxy, Autoproxy)>,
    tun_wanted: bool,
    tun_capability: TunCapability,
    /// The Core is known to be down, not running, or being started, stopped or restarted.
    busy: bool,
    core_generation: Option<u64>,
}

impl Gate {
    async fn read() -> Self {
        // Committed settings only: a draft the user has not saved must not withdraw an alert.
        let verge = Config::verge().await.data_arc();
        let manager = CoreManager::global();
        let busy = ALERTS.lock().is_active(Problem::Core)
            || matches!(*manager.get_running_mode(), RunningMode::NotRunning)
            || manager.lifecycle_lock.try_lock().is_err();
        Self {
            system_proxy_wanted: verge.enable_system_proxy.unwrap_or_default(),
            proxy_target: Sysopt::global().applied_target(),
            tun_wanted: verge.enable_tun_mode.unwrap_or_default(),
            tun_capability: tun_capability(&RUN_STATE.state()),
            busy,
            core_generation: manager.current_core_readiness_generation(),
        }
    }

    /// The verdict without probing, if the gate alone decides it.
    const fn system_proxy(&self) -> Option<Check> {
        if !self.system_proxy_wanted {
            Some(Check::NotWanted)
        } else if self.busy || self.proxy_target.is_none() {
            Some(Check::Unknown)
        } else {
            None
        }
    }

    const fn tun(&self) -> Option<Check> {
        if !self.tun_wanted {
            return Some(Check::NotWanted);
        }
        // A Core already reported down, or one being changed, would only repeat or fake a TUN alert.
        if self.busy {
            return Some(Check::Unknown);
        }
        match self.tun_capability {
            TunCapability::Settling => Some(Check::Unknown),
            TunCapability::Incapable => Some(Check::Broken),
            TunCapability::Capable => None,
        }
    }
}

/// Combines a probe with the gates read before and after it.
fn settle(before: &Gate, after: &Gate, decide: impl Fn(&Gate) -> Option<Check>, probed: Option<Check>) -> Check {
    decide(after).unwrap_or_else(|| {
        if before == after {
            probed.unwrap_or(Check::Unknown)
        } else {
            Check::Unknown
        }
    })
}

async fn check() {
    if Handle::global().is_exiting() {
        return;
    }
    let before = Gate::read().await;
    let system_proxy = match (before.system_proxy(), &before.proxy_target) {
        (None, Some((sys, auto))) => Some(check_system_proxy(sys, auto).await),
        _ => None,
    };
    let tun = match before.tun() {
        Some(_) => None,
        None => Some(check_tun().await),
    };
    let after = Gate::read().await;
    let system_proxy = settle(&before, &after, Gate::system_proxy, system_proxy);
    let tun = settle(&before, &after, Gate::tun, tun);

    let changes = {
        let mut alerts = ALERTS.lock();
        [
            alerts.check(Problem::SystemProxy, system_proxy),
            alerts.check(Problem::Tun, tun),
        ]
    };
    for change in changes.into_iter().flatten() {
        publish(change, CoreLoss::Crashed).await;
    }
}

/// What the OS proxy settings hold, as far as they could be read.
struct OsProxy {
    /// `Some(true)` when the global proxy is on and every protocol points at the target.
    global_matches: Option<bool>,
    pac: Option<Autoproxy>,
}

async fn check_system_proxy(sys: &Sysproxy, auto: &Autoproxy) -> Check {
    let target = sys.clone();
    let Ok(os) = tokio::task::spawn_blocking(move || OsProxy {
        global_matches: global_proxy_matches(&target),
        pac: Autoproxy::get_auto_proxy().ok(),
    })
    .await
    else {
        return Check::Unknown;
    };
    system_proxy_check(sys, auto, &os)
}

fn system_proxy_check(sys: &Sysproxy, auto: &Autoproxy, os: &OsProxy) -> Check {
    let healthy_if = |ok: bool| if ok { Check::Healthy } else { Check::Broken };
    if auto.enable {
        os.pac
            .as_ref()
            .map_or(Check::Unknown, |pac| healthy_if(pac.enable && pac.url == auto.url))
    } else if sys.enable {
        // A PAC script someone else switched on takes precedence over the global proxy.
        if os.pac.as_ref().is_some_and(|pac| pac.enable && !pac.url.is_empty()) {
            return Check::Broken;
        }
        os.global_matches.map_or(Check::Unknown, healthy_if)
    } else {
        // Nothing applied yet, or the app cleared the proxy on purpose.
        Check::Unknown
    }
}

/// Whether a `ProxyServer` value sends web traffic to the target.
///
/// The value is either one address for every protocol, or `protocol=address` entries. The
/// per-protocol form must name both HTTP and HTTPS, each once; every entry must point at the target.
fn proxy_server_points_at(value: &str, host: &str, port: u16) -> bool {
    const KNOWN: [&str; 4] = ["http", "https", "ftp", "socks"];
    let target = format!("{host}:{port}");
    let points_at = |address: &str| {
        let address = address.trim();
        address
            .strip_prefix("http://")
            .unwrap_or(address)
            .eq_ignore_ascii_case(&target)
    };
    let entries: Vec<&str> = value
        .split(';')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .collect();
    if !value.contains('=') {
        return matches!(entries.as_slice(), [single] if points_at(single));
    }
    let mut seen: Vec<std::string::String> = Vec::with_capacity(entries.len());
    for entry in entries {
        // Mixing a bare address with protocol entries is not a form Windows documents.
        let Some((protocol, address)) = entry.split_once('=') else {
            return false;
        };
        let protocol = protocol.trim().to_ascii_lowercase();
        if !KNOWN.contains(&protocol.as_str()) || seen.contains(&protocol) || !points_at(address) {
            return false;
        }
        seen.push(protocol);
    }
    ["http", "https"]
        .iter()
        .all(|required| seen.iter().any(|protocol| protocol == required))
}
#[cfg(windows)]
fn global_proxy_matches(target: &Sysproxy) -> Option<bool> {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    // The same values `Sysproxy::get_system_proxy` reads, which keeps only the `http=` entry.
    let settings = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings")
        .ok()?;
    let enabled = settings.get_value::<u32, _>("ProxyEnable").unwrap_or(0) == 1;
    let server = settings
        .get_value::<std::string::String, _>("ProxyServer")
        .unwrap_or_default();
    Some(enabled && proxy_server_points_at(&server, &target.host, target.port))
}

#[cfg(not(windows))]
fn global_proxy_matches(target: &Sysproxy) -> Option<bool> {
    let os = Sysproxy::get_system_proxy().ok()?;
    Some(os.enable && os.host == target.host && os.port == target.port)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Interface {
    Missing,
    Down,
    NoAddress,
    Up,
}

const fn interface_check(interface: Option<Interface>) -> Check {
    match interface {
        Some(Interface::Up) => Check::Healthy,
        Some(Interface::Missing | Interface::Down | Interface::NoAddress) => Check::Broken,
        None => Check::Unknown,
    }
}

async fn check_tun() -> Check {
    let Ok(Ok(config)) = timeout(REQUEST_TIMEOUT, Handle::mihomo().get_base_config()).await else {
        return Check::Unknown;
    };
    if !config.tun.enable {
        return Check::Broken;
    }
    let device = config.tun.device;
    if device.is_empty() {
        return Check::Healthy;
    }
    let interface = tokio::task::spawn_blocking(move || interface_state(&device))
        .await
        .ok()
        .flatten();
    interface_check(interface)
}

/// Finds the adapter by its friendly name; `None` when the adapters could not be listed.
#[cfg(windows)]
#[allow(unsafe_code)]
fn interface_state(name: &str) -> Option<Interface> {
    use windows_sys::Win32::{
        Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR},
        NetworkManagement::{
            IpHelper::{
                GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses,
                IP_ADAPTER_ADDRESSES_LH,
            },
            Ndis::IfOperStatusUp,
        },
        Networking::WinSock::AF_UNSPEC,
    };

    let wanted: Vec<u16> = name.encode_utf16().collect();
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size: u32 = 16 * 1024;
    for _ in 0..3 {
        // u64 elements keep the buffer aligned for the adapter structs.
        let mut buffer = vec![0_u64; (size as usize).div_ceil(8)];
        let first = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: `first` points at a writable, aligned buffer of `size` bytes or more, and
        // `size` is writable.
        let result =
            unsafe { GetAdaptersAddresses(u32::from(AF_UNSPEC), flags, std::ptr::null(), first, &raw mut size) };
        if result == ERROR_BUFFER_OVERFLOW {
            continue;
        }
        if result != NO_ERROR {
            return None;
        }
        let mut current = first.cast_const();
        while !current.is_null() {
            // SAFETY: the list lives in `buffer`, which outlives this loop, and each `Next` is
            // either null or another entry of it.
            let adapter = unsafe { &*current };
            // SAFETY: `FriendlyName` is a NUL-terminated wide string inside `buffer`.
            let friendly = unsafe { wide_str(adapter.FriendlyName) };
            if friendly == wanted.as_slice() {
                return Some(if adapter.OperStatus != IfOperStatusUp {
                    Interface::Down
                } else if adapter.FirstUnicastAddress.is_null() {
                    Interface::NoAddress
                } else {
                    Interface::Up
                });
            }
            current = adapter.Next;
        }
        return Some(Interface::Missing);
    }
    None
}

/// # Safety
/// `text` is null or points at a NUL-terminated wide string that outlives the result.
#[cfg(windows)]
#[allow(unsafe_code)]
const unsafe fn wide_str<'a>(text: *const u16) -> &'a [u16] {
    if text.is_null() {
        return &[];
    }
    let mut len = 0;
    // SAFETY: the caller guarantees a terminator, so every read up to it is in bounds.
    while unsafe { *text.add(len) } != 0 {
        len += 1;
    }
    // SAFETY: `len` elements were just read from `text`.
    unsafe { std::slice::from_raw_parts(text, len) }
}

#[cfg(not(windows))]
fn interface_state(name: &str) -> Option<Interface> {
    use network_interface::{NetworkInterface, NetworkInterfaceConfig as _};
    let interfaces = NetworkInterface::show().ok()?;
    Some(
        interfaces
            .iter()
            .find(|interface| interface.name == name)
            .map_or(Interface::Missing, |interface| {
                if interface.addr.is_empty() {
                    Interface::NoAddress
                } else {
                    Interface::Up
                }
            }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn global(enable: bool, port: u16) -> Sysproxy {
        Sysproxy {
            enable,
            host: "127.0.0.1".to_owned(),
            port,
            bypass: "localhost".to_owned(),
        }
    }

    fn pac(enable: bool, url: &str) -> Autoproxy {
        Autoproxy {
            enable,
            url: url.to_owned(),
        }
    }

    fn os(global_matches: Option<bool>, pac: Option<Autoproxy>) -> OsProxy {
        OsProxy { global_matches, pac }
    }

    fn gate(tun_capability: TunCapability, busy: bool) -> Gate {
        Gate {
            system_proxy_wanted: true,
            proxy_target: Some((global(true, 7897), pac(false, ""))),
            tun_wanted: true,
            tun_capability,
            busy,
            core_generation: Some(1),
        }
    }

    #[test]
    fn a_global_proxy_must_match_and_not_be_shadowed_by_a_pac() {
        let want = global(true, 7897);
        let off = pac(false, "");
        assert_eq!(
            system_proxy_check(&want, &off, &os(Some(true), Some(pac(false, "")))),
            Check::Healthy
        );
        assert_eq!(system_proxy_check(&want, &off, &os(Some(false), None)), Check::Broken);
        assert_eq!(
            system_proxy_check(&want, &off, &os(Some(true), Some(pac(true, "http://elsewhere/pac")))),
            Check::Broken
        );
        assert_eq!(system_proxy_check(&want, &off, &os(None, None)), Check::Unknown);
    }

    #[test]
    fn pac_mode_compares_the_pac_url() {
        let want = pac(true, "http://127.0.0.1:33331/commands/pac");
        let sys = global(false, 7897);
        assert_eq!(
            system_proxy_check(
                &sys,
                &want,
                &os(None, Some(pac(true, "http://127.0.0.1:33331/commands/pac")))
            ),
            Check::Healthy
        );
        assert_eq!(
            system_proxy_check(&sys, &want, &os(None, Some(pac(false, "")))),
            Check::Broken
        );
    }

    #[test]
    fn nothing_applied_is_not_a_failure() {
        assert_eq!(
            system_proxy_check(&global(false, 7897), &pac(false, ""), &os(Some(false), None)),
            Check::Unknown
        );
    }

    #[test]
    fn a_single_address_must_be_the_proxy() {
        assert!(proxy_server_points_at("127.0.0.1:7897", "127.0.0.1", 7897));
        assert!(proxy_server_points_at("http://127.0.0.1:7897", "127.0.0.1", 7897));
        assert!(!proxy_server_points_at("127.0.0.1:7890", "127.0.0.1", 7897));
        assert!(!proxy_server_points_at(
            "127.0.0.1:7897;127.0.0.1:7897",
            "127.0.0.1",
            7897
        ));
        assert!(!proxy_server_points_at("", "127.0.0.1", 7897));
    }

    #[test]
    fn per_protocol_entries_must_cover_http_and_https_at_the_proxy() {
        let ok = |value| proxy_server_points_at(value, "127.0.0.1", 7897);
        assert!(ok("http=127.0.0.1:7897;https=127.0.0.1:7897"));
        assert!(ok("HTTP=127.0.0.1:7897;https=127.0.0.1:7897;socks=127.0.0.1:7897"));
        assert!(!ok("http=127.0.0.1:7897"), "HTTPS has no proxy");
        assert!(!ok("http=127.0.0.1:7897;https=10.0.0.2:8080"));
        assert!(!ok("http=127.0.0.1:7897;https=127.0.0.1:7897;socks=10.0.0.2:1080"));
        assert!(
            !ok("http=127.0.0.1:7897;http=127.0.0.1:7897;https=127.0.0.1:7897"),
            "duplicate"
        );
        assert!(
            !ok("http=127.0.0.1:7897;https=127.0.0.1:7897;gopher=127.0.0.1:7897"),
            "unknown"
        );
        assert!(!ok("127.0.0.1:7897;https=127.0.0.1:7897"), "mixed forms");
    }
    #[test]
    fn an_adapter_that_is_down_or_unaddressed_is_broken() {
        assert_eq!(interface_check(Some(Interface::Up)), Check::Healthy);
        assert_eq!(interface_check(Some(Interface::Down)), Check::Broken);
        assert_eq!(interface_check(Some(Interface::NoAddress)), Check::Broken);
        assert_eq!(interface_check(Some(Interface::Missing)), Check::Broken);
        assert_eq!(interface_check(None), Check::Unknown);
    }

    #[test]
    fn a_tun_alert_survives_a_moment_without_capability() {
        let mut alerts = Alerts::default();
        for _ in 0..3 {
            alerts.check(Problem::Tun, interface_check(Some(Interface::Down)));
        }
        assert!(alerts.is_active(Problem::Tun));

        let settling = gate(TunCapability::Settling, false).tun();
        assert_eq!(settling, Some(Check::Unknown));
        assert_eq!(alerts.check(Problem::Tun, Check::Unknown), None);
        assert!(
            alerts.is_active(Problem::Tun),
            "a privileged operation must not withdraw it"
        );
    }

    #[test]
    fn tun_that_cannot_run_but_is_still_wanted_is_broken() {
        assert_eq!(gate(TunCapability::Incapable, false).tun(), Some(Check::Broken));
        assert_eq!(
            gate(TunCapability::Incapable, true).tun(),
            Some(Check::Unknown),
            "a Core already down or being changed decides nothing about TUN"
        );
        let mut off = gate(TunCapability::Incapable, false);
        off.tun_wanted = false;
        assert_eq!(off.tun(), Some(Check::NotWanted));
    }

    #[test]
    fn a_reading_taken_across_a_change_is_discarded() {
        let before = gate(TunCapability::Capable, false);
        let mut restarted = before.clone();
        restarted.core_generation = Some(2);
        assert_eq!(settle(&before, &before, Gate::tun, Some(Check::Broken)), Check::Broken);
        assert_eq!(
            settle(&before, &restarted, Gate::tun, Some(Check::Broken)),
            Check::Unknown
        );

        let mut turned_off = before.clone();
        turned_off.tun_wanted = false;
        assert_eq!(
            settle(&before, &turned_off, Gate::tun, Some(Check::Broken)),
            Check::NotWanted
        );

        let mut busy = before.clone();
        let mut retargeted = before.clone();
        retargeted.proxy_target = Some((global(true, 7890), pac(false, "")));
        assert_eq!(
            settle(&before, &retargeted, Gate::system_proxy, Some(Check::Broken)),
            Check::Unknown,
            "the user moved the proxy while it was being read"
        );
        let mut writing = before.clone();
        writing.proxy_target = None;
        assert_eq!(
            settle(&before, &writing, Gate::system_proxy, Some(Check::Broken)),
            Check::Unknown
        );
        busy.busy = true;
        assert_eq!(
            settle(&before, &busy, Gate::system_proxy, Some(Check::Broken)),
            Check::Unknown
        );
    }
}
