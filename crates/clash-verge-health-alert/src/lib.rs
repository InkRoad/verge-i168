//! Decides when a proxy path the user turned on has failed, and when it is back.
//!
//! Polled checks are debounced so a write in progress or a slow reply is not reported, and each
//! failure is reported once until it recovers. Event-driven failures, such as a core exit the app
//! observed directly, need no debounce.

/// A proxy path that can fail behind the user's back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    SystemProxy,
    Tun,
    Core,
}

impl Problem {
    pub const ALL: [Self; 3] = [Self::SystemProxy, Self::Tun, Self::Core];

    const fn index(self) -> usize {
        match self {
            Self::SystemProxy => 0,
            Self::Tun => 1,
            Self::Core => 2,
        }
    }
}

/// One polled reading of a proxy path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Healthy,
    Broken,
    /// No trustworthy reading, for example while the app is changing the path itself.
    Unknown,
    /// The user has the path turned off, so its state is nobody's concern.
    NotWanted,
}

/// What the caller should tell the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Raised(Problem),
    Recovered(Problem),
    /// The user turned the failed path off; the alert ends without a recovery.
    Withdrawn(Problem),
}

/// Consecutive broken readings before an alert.
const RAISE_AFTER: u8 = 3;
/// Consecutive healthy readings before an alert ends.
const RECOVER_AFTER: u8 = 2;

#[derive(Clone, Copy, Debug, Default)]
struct Track {
    active: bool,
    broken: u8,
    healthy: u8,
}

#[derive(Debug, Default)]
pub struct Alerts {
    tracks: [Track; 3],
}

impl Alerts {
    pub const fn is_active(&self, problem: Problem) -> bool {
        self.tracks[problem.index()].active
    }

    pub fn active(&self) -> impl Iterator<Item = Problem> + '_ {
        Problem::ALL.into_iter().filter(|problem| self.is_active(*problem))
    }

    pub const fn check(&mut self, problem: Problem, check: Check) -> Option<Change> {
        let track = &mut self.tracks[problem.index()];
        match check {
            Check::Unknown => {
                track.broken = 0;
                track.healthy = 0;
                None
            }
            Check::NotWanted => {
                let was_active = track.active;
                *track = Track {
                    active: false,
                    broken: 0,
                    healthy: 0,
                };
                if was_active {
                    Some(Change::Withdrawn(problem))
                } else {
                    None
                }
            }
            Check::Broken => {
                track.healthy = 0;
                track.broken = track.broken.saturating_add(1);
                if !track.active && track.broken >= RAISE_AFTER {
                    track.active = true;
                    Some(Change::Raised(problem))
                } else {
                    None
                }
            }
            Check::Healthy => {
                track.broken = 0;
                if !track.active {
                    return None;
                }
                track.healthy = track.healthy.saturating_add(1);
                if track.healthy >= RECOVER_AFTER {
                    track.active = false;
                    track.healthy = 0;
                    Some(Change::Recovered(problem))
                } else {
                    None
                }
            }
        }
    }

    /// Raises at once, for a failure observed directly rather than polled.
    pub const fn raise(&mut self, problem: Problem) -> Option<Change> {
        let track = &mut self.tracks[problem.index()];
        track.broken = 0;
        track.healthy = 0;
        if track.active {
            None
        } else {
            track.active = true;
            Some(Change::Raised(problem))
        }
    }

    /// Ends at once, for a recovery observed directly rather than polled.
    pub const fn resolve(&mut self, problem: Problem) -> Option<Change> {
        let track = &mut self.tracks[problem.index()];
        track.broken = 0;
        track.healthy = 0;
        if track.active {
            track.active = false;
            Some(Change::Recovered(problem))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(alerts: &mut Alerts, problem: Problem, checks: &[Check]) -> Vec<Change> {
        checks
            .iter()
            .filter_map(|check| alerts.check(problem, *check))
            .collect()
    }

    #[test]
    fn a_blip_is_not_an_alert() {
        let mut alerts = Alerts::default();
        let checks = [
            Check::Broken,
            Check::Broken,
            Check::Healthy,
            Check::Broken,
            Check::Broken,
        ];
        assert!(run(&mut alerts, Problem::SystemProxy, &checks).is_empty());
        assert!(!alerts.is_active(Problem::SystemProxy));
    }

    #[test]
    fn a_sustained_failure_is_reported_once() {
        let mut alerts = Alerts::default();
        let changes = run(&mut alerts, Problem::Tun, &[Check::Broken; 10]);
        assert_eq!(changes, [Change::Raised(Problem::Tun)]);
        assert!(alerts.is_active(Problem::Tun));
    }

    #[test]
    fn recovery_needs_consecutive_healthy_readings() {
        let mut alerts = Alerts::default();
        run(&mut alerts, Problem::Tun, &[Check::Broken; 3]);
        let changes = run(
            &mut alerts,
            Problem::Tun,
            &[Check::Healthy, Check::Broken, Check::Healthy, Check::Healthy],
        );
        assert_eq!(changes, [Change::Recovered(Problem::Tun)]);
        assert!(!alerts.is_active(Problem::Tun));
    }

    #[test]
    fn unknown_readings_neither_raise_nor_recover() {
        let mut alerts = Alerts::default();
        let checks = [
            Check::Broken,
            Check::Broken,
            Check::Unknown,
            Check::Broken,
            Check::Broken,
        ];
        assert!(run(&mut alerts, Problem::SystemProxy, &checks).is_empty());

        run(&mut alerts, Problem::SystemProxy, &[Check::Broken; 3]);
        let changes = run(
            &mut alerts,
            Problem::SystemProxy,
            &[Check::Healthy, Check::Unknown, Check::Healthy],
        );
        assert!(changes.is_empty(), "the gap restarts the recovery count");
        assert!(alerts.is_active(Problem::SystemProxy));
    }

    #[test]
    fn turning_the_path_off_withdraws_the_alert_quietly() {
        let mut alerts = Alerts::default();
        run(&mut alerts, Problem::SystemProxy, &[Check::Broken; 3]);
        assert_eq!(
            alerts.check(Problem::SystemProxy, Check::NotWanted),
            Some(Change::Withdrawn(Problem::SystemProxy))
        );
        assert_eq!(alerts.check(Problem::SystemProxy, Check::NotWanted), None);
        assert!(run(&mut alerts, Problem::SystemProxy, &[Check::Broken; 2]).is_empty());
    }

    #[test]
    fn direct_events_skip_the_debounce_and_do_not_repeat() {
        let mut alerts = Alerts::default();
        assert_eq!(alerts.raise(Problem::Core), Some(Change::Raised(Problem::Core)));
        assert_eq!(alerts.raise(Problem::Core), None);
        assert_eq!(alerts.resolve(Problem::Core), Some(Change::Recovered(Problem::Core)));
        assert_eq!(alerts.resolve(Problem::Core), None);
    }

    #[test]
    fn problems_are_tracked_independently() {
        let mut alerts = Alerts::default();
        alerts.raise(Problem::Core);
        run(&mut alerts, Problem::Tun, &[Check::Broken; 3]);
        assert_eq!(alerts.active().collect::<Vec<_>>(), [Problem::Tun, Problem::Core]);
    }
}
