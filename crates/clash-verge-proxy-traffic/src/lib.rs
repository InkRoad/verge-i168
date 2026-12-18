//! Proxy-only traffic accounting.
//!
//! mihomo reports cumulative byte counters for each open connection. A connection counts when
//! an application opened it and its outbound (the first entry of `chains`) is a real proxy.
//! Built-in outbounds such as `DIRECT` never reach the subscription, and the core's own `Inner`
//! connections repeat the bytes of the application connection they carry through a
//! `dialer-proxy` chain. A connection is counted once however many proxies it is chained through.
//!
//! The totals are an estimate from periodic snapshots: a connection that opens and closes
//! between two snapshots, and the bytes a connection moves after its last snapshot, are missed.

use std::collections::{BTreeMap, HashMap};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// Names of the built-in outbounds, used when the runtime type of an outbound is unknown.
const BUILTIN_OUTBOUND_NAMES: [&str; 5] = ["DIRECT", "REJECT", "REJECT-DROP", "PASS", "COMPATIBLE"];
const DAY_FORMAT: &str = "%Y-%m-%d";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TrafficBytes {
    pub upload: u64,
    pub download: u64,
}

impl TrafficBytes {
    pub const fn is_zero(self) -> bool {
        self.upload == 0 && self.download == 0
    }

    const fn add(&mut self, other: Self) {
        self.upload = self.upload.saturating_add(other.upload);
        self.download = self.download.saturating_add(other.download);
    }
}

/// How a connection left the core.
pub struct Route<'a> {
    /// Opened by the core itself, for example the hop a `dialer-proxy` chain runs over.
    pub inner: bool,
    /// The first entry of `chains`.
    pub outbound: Option<&'a str>,
    /// Whether the outbound's runtime type is a built-in policy, when the type is known.
    pub outbound_is_builtin: Option<bool>,
}

impl Route<'_> {
    pub fn counts(&self) -> bool {
        if self.inner {
            return false;
        }
        match (self.outbound, self.outbound_is_builtin) {
            (None, _) => false,
            (Some(_), Some(builtin)) => !builtin,
            (Some(name), None) => !BUILTIN_OUTBOUND_NAMES.contains(&name),
        }
    }
}

/// One connection from a mihomo `/connections` snapshot.
pub struct Sample<'a> {
    pub id: &'a str,
    pub upload: u64,
    pub download: u64,
    pub counts: bool,
}

/// Turns successive connection snapshots into the bytes proxied between them.
#[derive(Debug, Default)]
pub struct Accountant {
    seen: HashMap<String, TrafficBytes>,
    primed: bool,
}

impl Accountant {
    /// Returns the proxied bytes added since the previous snapshot.
    ///
    /// The first snapshot only records a baseline: its connections may have been counted by an
    /// earlier run, because the core outlives the app. A connection that first appears later is
    /// new, so all of its bytes count.
    pub fn observe<'a>(&mut self, samples: impl IntoIterator<Item = Sample<'a>>) -> TrafficBytes {
        let mut seen = HashMap::with_capacity(self.seen.len());
        let mut delta = TrafficBytes::default();
        for sample in samples {
            let current = TrafficBytes {
                upload: sample.upload,
                download: sample.download,
            };
            if self.primed && sample.counts {
                let previous = self.seen.get(sample.id).copied().unwrap_or_default();
                delta.add(TrafficBytes {
                    upload: current.upload.saturating_sub(previous.upload),
                    download: current.download.saturating_sub(previous.download),
                });
            }
            seen.insert(sample.id.to_owned(), current);
        }
        self.seen = seen;
        self.primed = true;
        delta
    }

    /// Makes the next snapshot a baseline again, so nothing before it is counted.
    pub fn rebaseline(&mut self) {
        self.seen.clear();
        self.primed = false;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ProxyTrafficSummary {
    pub today: TrafficBytes,
    pub total: TrafficBytes,
    /// False when the saved totals could not be loaded; counting then is not persisted.
    pub persisted: bool,
}

/// Proxied traffic of one local calendar day.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct DailyProxyTraffic {
    /// `YYYY-MM-DD`.
    pub date: String,
    pub upload: u64,
    pub download: u64,
}

/// Persisted per-day totals of proxied traffic.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ledger {
    #[serde(default)]
    days: BTreeMap<String, TrafficBytes>,
}

impl Ledger {
    pub fn record(&mut self, day: NaiveDate, bytes: TrafficBytes) {
        if bytes.is_zero() {
            return;
        }
        self.days
            .entry(day.format(DAY_FORMAT).to_string())
            .or_default()
            .add(bytes);
    }

    pub fn reset(&mut self) {
        self.days.clear();
    }

    pub fn summary(&self, today: NaiveDate) -> ProxyTrafficSummary {
        let mut summary = ProxyTrafficSummary {
            persisted: true,
            ..ProxyTrafficSummary::default()
        };
        for (key, bytes) in &self.days {
            let Ok(day) = NaiveDate::parse_from_str(key, DAY_FORMAT) else {
                continue;
            };
            summary.total.add(*bytes);
            if day == today {
                summary.today.add(*bytes);
            }
        }
        summary
    }

    /// Days with traffic, oldest first.
    pub fn daily(&self) -> Vec<DailyProxyTraffic> {
        self.days
            .iter()
            .filter(|(key, _)| NaiveDate::parse_from_str(key, DAY_FORMAT).is_ok())
            .map(|(key, bytes)| DailyProxyTraffic {
                date: key.clone(),
                upload: bytes.upload,
                download: bytes.download,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proxied(id: &str, upload: u64, download: u64) -> Sample<'_> {
        Sample {
            id,
            upload,
            download,
            counts: true,
        }
    }

    fn direct(id: &str, upload: u64, download: u64) -> Sample<'_> {
        Sample {
            id,
            upload,
            download,
            counts: false,
        }
    }

    fn route(inner: bool, outbound: Option<&str>, outbound_is_builtin: Option<bool>) -> Route<'_> {
        Route {
            inner,
            outbound,
            outbound_is_builtin,
        }
    }

    fn day(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, DAY_FORMAT).unwrap()
    }

    #[test]
    fn runtime_type_decides_when_known() {
        assert!(route(false, Some("HK 01"), Some(false)).counts());
        // A custom alias of DIRECT has a non-builtin name but a builtin type.
        assert!(!route(false, Some("my-direct"), Some(true)).counts());
        assert!(!route(false, Some("DIRECT"), Some(true)).counts());
    }

    #[test]
    fn builtin_names_decide_when_the_type_is_unknown() {
        assert!(route(false, Some("HK 01"), None).counts());
        for name in BUILTIN_OUTBOUND_NAMES {
            assert!(!route(false, Some(name), None).counts());
        }
        assert!(!route(false, None, None).counts());
    }

    #[test]
    fn inner_connections_never_count() {
        assert!(!route(true, Some("JP 03"), Some(false)).counts());
        assert!(!route(true, Some("JP 03"), None).counts());
    }

    #[test]
    fn dialer_proxy_chain_counts_the_application_connection_once() {
        // mihomo reports the application connection and the core's Inner hop under different
        // ids with identical byte deltas.
        let app = route(false, Some("Chain exit"), Some(false)).counts();
        let hop = route(true, Some("JP 03"), Some(false)).counts();
        let snapshot = |up: u64, down: u64| {
            [
                Sample {
                    id: "app",
                    upload: up,
                    download: down,
                    counts: app,
                },
                Sample {
                    id: "inner",
                    upload: up,
                    download: down,
                    counts: hop,
                },
            ]
        };
        let mut accountant = Accountant::default();
        accountant.observe(snapshot(100, 100));
        assert_eq!(
            accountant.observe(snapshot(132, 128)),
            TrafficBytes {
                upload: 32,
                download: 28
            }
        );
        assert_eq!(
            accountant.observe(snapshot(168, 160)),
            TrafficBytes {
                upload: 36,
                download: 32
            }
        );
    }

    #[test]
    fn first_snapshot_is_a_baseline() {
        let mut accountant = Accountant::default();
        assert_eq!(accountant.observe([proxied("a", 100, 900)]), TrafficBytes::default());
        assert_eq!(
            accountant.observe([proxied("a", 150, 1000)]),
            TrafficBytes {
                upload: 50,
                download: 100
            }
        );
    }

    #[test]
    fn counts_new_proxied_connections_in_full_and_skips_others() {
        let mut accountant = Accountant::default();
        accountant.observe([]);
        let delta = accountant.observe([proxied("a", 10, 20), direct("b", 1000, 2000)]);
        assert_eq!(
            delta,
            TrafficBytes {
                upload: 10,
                download: 20
            }
        );
    }

    #[test]
    fn forgets_closed_connections() {
        let mut accountant = Accountant::default();
        accountant.observe([proxied("a", 10, 10)]);
        accountant.observe([]);
        // The same id reappearing is a new connection, counted from zero.
        assert_eq!(
            accountant.observe([proxied("a", 5, 5)]),
            TrafficBytes { upload: 5, download: 5 }
        );
    }

    #[test]
    fn shrinking_counters_never_go_negative() {
        let mut accountant = Accountant::default();
        accountant.observe([proxied("a", 100, 100)]);
        assert_eq!(
            accountant.observe([proxied("a", 40, 120)]),
            TrafficBytes {
                upload: 0,
                download: 20
            }
        );
    }

    #[test]
    fn rebaseline_drops_bytes_before_the_next_snapshot() {
        let mut accountant = Accountant::default();
        accountant.observe([proxied("a", 10, 10)]);
        accountant.rebaseline();
        assert!(accountant.observe([proxied("a", 50, 50)]).is_zero());
        assert_eq!(
            accountant.observe([proxied("a", 60, 70)]),
            TrafficBytes {
                upload: 10,
                download: 20
            }
        );
    }

    #[test]
    fn summary_splits_today_and_total() {
        let mut ledger = Ledger::default();
        let one = TrafficBytes {
            upload: 1,
            download: 10,
        };
        ledger.record(day("2026-11-30"), one);
        ledger.record(day("2026-12-01"), one);
        ledger.record(day("2026-12-17"), one);
        ledger.record(day("2026-12-17"), one);
        let summary = ledger.summary(day("2026-12-17"));
        assert_eq!(
            summary.today,
            TrafficBytes {
                upload: 2,
                download: 20
            }
        );
        assert_eq!(
            summary.total,
            TrafficBytes {
                upload: 4,
                download: 40
            }
        );
        let daily = ledger.daily();
        assert_eq!(
            daily.iter().map(|d| d.date.as_str()).collect::<Vec<_>>(),
            ["2026-11-30", "2026-12-01", "2026-12-17"]
        );
        assert_eq!((daily[2].upload, daily[2].download), (2, 20));
    }

    #[test]
    fn zero_bytes_add_no_day() {
        let mut ledger = Ledger::default();
        ledger.record(day("2026-12-17"), TrafficBytes::default());
        assert_eq!(ledger, Ledger::default());
    }

    #[test]
    fn reset_clears_totals() {
        let mut ledger = Ledger::default();
        ledger.record(day("2026-12-17"), TrafficBytes { upload: 1, download: 1 });
        ledger.reset();
        let summary = ledger.summary(day("2026-12-17"));
        assert!(summary.total.is_zero());
        assert!(ledger.daily().is_empty());
    }

    #[test]
    fn ledger_round_trips_and_tolerates_missing_fields() {
        let mut ledger = Ledger::default();
        ledger.record(day("2026-12-17"), TrafficBytes { upload: 3, download: 4 });
        let json = serde_json::to_string(&ledger).unwrap();
        assert_eq!(serde_json::from_str::<Ledger>(&json).unwrap(), ledger);
        assert_eq!(serde_json::from_str::<Ledger>("{}").unwrap(), Ledger::default());
        // Files written before `since` was dropped keep their totals.
        let old = r#"{"since":5,"days":{"2026-12-17":{"upload":3,"download":4}}}"#;
        assert_eq!(serde_json::from_str::<Ledger>(old).unwrap(), ledger);
    }
}
