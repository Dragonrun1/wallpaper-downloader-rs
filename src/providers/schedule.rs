// src/providers/schedule.rs
/*
Copyright © 2026 Michael Cummings <mgcummings@yahoo.com>

This program is free software: you can redistribute it and/or modify
it under the terms of the GNU General Public License as published by
the Free Software Foundation, either version 3 of the License, or
(at your option) any later version.

This program is distributed in the hope that it will be useful,
but WITHOUT ANY WARRANTY; without even the implied warranty of
MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
GNU General Public License for more details.

You should have received a copy of the GNU General Public License
along with this program. If not, see <https://www.gnu.org/licenses/>.

SPDX-License-Identifier: GPL-3.0-or-later
*/

//! When each provider may be checked. Pure rules plus a small persisted log,
//! so limits hold across restarts and none of this needs a UI or a network.

use po_bundle::tr;
use std::{
    collections::BTreeMap,
    io,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use super::{
    ProviderId,
    harvest::HarvestResult,
    net::{RateLimited, rate_limit},
};
use crate::IntervalUnit;
use crate::config::ProvidersConfig;
use crate::files::AppFile;
use serde::{Deserialize, Serialize};

/// Failed checks wait longer each time, up to this.
const MAX_BACKOFF: Duration = Duration::from_secs(6 * 3600);

/// The longest we'll honor a service's `Retry-After`.
pub const MAX_RETRY_AFTER: Duration = Duration::from_secs(24 * 3600);

/// How long to wait after a rate limit that didn't say how long (it doubles
/// with each consecutive failure).
const DEFAULT_RATE_LIMIT_WAIT: Duration = Duration::from_secs(15 * 60);

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// "45s", "10m", "3h 12m", "1d 2h".
pub fn fmt_duration(d: Duration) -> String {
    let secs = d.as_secs();
    let (days, hours, mins) = (secs / 86_400, secs % 86_400 / 3600, secs % 3600 / 60);
    let text = match (days, hours, mins) {
        (0, 0, 0) => tr!("duration" => "{secs}s", secs = secs),
        (0, 0, m) => tr!("duration" => "{mins}m", mins = m),
        (0, h, 0) => tr!("duration" => "{hours}h", hours = h),
        (0, h, m) => tr!("duration" => "{hours}h {mins}m", hours = h, mins = m),
        (d, 0, _) => tr!("duration" => "{days}d", days = d),
        (d, h, _) => tr!("duration" => "{days}d {hours}h", days = d, hours = h),
    };
    text.into_owned()
}

// ─── Settings ───────────────────────────────────────────────────────────────

// Defined in the UI files and shared with the Changer; see `crate::interval`.
pub use crate::Interval;

/// The schedule shared by every provider. A provider can override the
/// interval in its own settings, but never go below its own minimum.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ScheduleConfig {
    pub enabled: bool,
    pub interval: Interval,
}

impl Default for ScheduleConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            interval: Interval {
                every: 6,
                unit: IntervalUnit::Hours,
            },
        }
    }
}

/// The shortest gap allowed between two checks of a provider. It protects
/// the service and can't be configured away.
pub fn floor(cfg: &ProvidersConfig, id: ProviderId) -> Duration {
    id.source().min_interval(&cfg.settings_for(id))
}

/// The gap the user asked for (the provider's own setting, else the shared
/// one), raised to the provider's minimum if it's shorter.
pub fn interval(cfg: &ProvidersConfig, id: ProviderId) -> Duration {
    cfg.settings_for(id)
        .interval
        .unwrap_or_else(|| cfg.schedule.interval.clone())
        .duration()
        .max(floor(cfg, id))
}

fn backoff(failures: u32, floor: Duration) -> Duration {
    if failures == 0 {
        return Duration::ZERO;
    }
    floor.saturating_mul(1 << failures.min(10)).min(MAX_BACKOFF)
}

// ─── What has happened so far ───────────────────────────────────────────────

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProviderRun {
    /// Unix seconds of the last check, successful or not.
    pub last_attempt: u64,
    pub last_success: u64,
    /// Consecutive failures; reset by a success.
    pub failures: u32,
    pub last_error: Option<String>,
    /// Unix seconds. A service asked us to wait: no check before this, manual or not.
    pub not_before: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    /// The timer fired: obey the interval and any backoff.
    Scheduled,
    /// The user pressed "Download now": only the provider's minimum applies.
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    Run,
    /// Not yet; this long to go.
    Wait(Duration),
    /// Disabled, or the schedule is off.
    Off,
}

/// The result of `Runs::plan`.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub due: Vec<ProviderId>,
    pub waiting: Vec<(ProviderId, Duration)>,
}

const FILE: AppFile = AppFile::data("runs.toml");

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Runs {
    providers: BTreeMap<String, ProviderRun>,
}

impl Runs {
    /// Never fails: a missing or unreadable file means nothing has run yet.
    pub fn load() -> Self {
        FILE.load_toml_or_default()
    }

    /// Serializes now and writes in the background (see `files::save_toml_later`).
    pub fn save(&self) -> io::Result<()> {
        FILE.save_toml_later(self)
    }

    pub fn get(&self, id: ProviderId) -> Option<&ProviderRun> {
        self.providers.get(id.key())
    }

    /// May this provider be checked right now?
    pub fn check(
        &self,
        cfg: &ProvidersConfig,
        id: ProviderId,
        trigger: Trigger,
        now: u64,
    ) -> Check {
        if !cfg.settings_for(id).enabled || (trigger == Trigger::Scheduled && !cfg.schedule.enabled)
        {
            return Check::Off;
        }
        let Some(run) = self.get(id).filter(|r| r.last_attempt > 0) else {
            return Check::Run; // never checked
        };

        let floor = floor(cfg, id);
        let gap = match trigger {
            Trigger::Manual => floor,
            Trigger::Scheduled => interval(cfg, id).max(backoff(run.failures, floor)),
        };
        // A clock that moved backwards must not freeze the provider for ages
        let not_before = run.not_before.min(now + MAX_RETRY_AFTER.as_secs());
        let ready_at = (run.last_attempt.min(now) + gap.as_secs()).max(not_before);
        if now >= ready_at {
            Check::Run
        } else {
            Check::Wait(Duration::from_secs(ready_at - now))
        }
    }

    /// A one-line status for the UI, e.g. "Next check in 3h 12m · last check 2h ago".
    pub fn describe(&self, cfg: &ProvidersConfig, id: ProviderId, now: u64) -> String {
        if !cfg.settings_for(id).enabled {
            return tr!("Disabled").to_owned();
        }
        let limited = self.get(id).is_some_and(|run| run.not_before > now);
        let next = match self.check(cfg, id, Trigger::Scheduled, now) {
            Check::Run => tr!("Due now").to_owned(),
            Check::Wait(d) if limited => tr!(
                "Rate limited by the service · next check in {wait}",
                wait = fmt_duration(d)
            )
            .into_owned(),
            Check::Wait(d) => tr!("Next check in {wait}", wait = fmt_duration(d)).into_owned(),
            Check::Off => tr!("Automatic checks are off").to_owned(),
        };
        match self.get(id) {
            Some(run) if run.last_error.is_some() => {
                let error = run.last_error.as_deref().unwrap_or_default();
                let short: String = error.chars().take(140).collect();
                let dots = if error.chars().count() > 140 {
                    "…"
                } else {
                    ""
                };
                tr!(
                    "{status} · last check failed: {error}",
                    status = next,
                    error = format!("{short}{dots}")
                )
                .into_owned()
            }
            Some(run) if run.last_success > 0 => tr!(
                "{status} · last check {ago} ago",
                status = next,
                ago = fmt_duration(Duration::from_secs(now.saturating_sub(run.last_success)))
            )
            .into_owned(),
            _ => next,
        }
    }

    /// What a check may do right now: which providers to run, and which have
    /// to wait (and for how long).
    pub fn plan(&self, cfg: &ProvidersConfig, trigger: Trigger, now: u64) -> Plan {
        let mut plan = Plan::default();
        for id in ProviderId::ALL {
            match self.check(cfg, id, trigger, now) {
                Check::Run => plan.due.push(id),
                Check::Wait(d) => plan.waiting.push((id, d)),
                Check::Off => {}
            }
        }
        plan
    }

    /// Note that a provider was checked. `error` is `None` on success
    /// (including "nothing new").
    pub fn record(&mut self, id: ProviderId, now: u64, error: Option<String>) {
        match error {
            None => {
                let run = self.providers.entry(id.key().to_owned()).or_default();
                run.last_attempt = now;
                run.last_success = now;
                run.failures = 0;
                run.last_error = None;
                run.not_before = 0;
            }
            Some(e) => self.record_failure(id, now, e, None),
        }
    }

    /// Note a failed check. If the service asked us to slow down, honour its
    /// `Retry-After`, or wait a growing default when it didn't say.
    pub fn record_failure(
        &mut self,
        id: ProviderId,
        now: u64,
        error: String,
        limited: Option<&RateLimited>,
    ) {
        let run = self.providers.entry(id.key().to_owned()).or_default();
        run.last_attempt = now;
        run.failures = run.failures.saturating_add(1);
        run.last_error = Some(error);
        if let Some(limit) = limited {
            let wait = limit
                .retry_after
                .map(|d| d.min(MAX_RETRY_AFTER))
                .unwrap_or_else(|| backoff(run.failures, DEFAULT_RATE_LIMIT_WAIT));
            run.not_before = now + wait.as_secs();
        }
    }

    pub fn record_all(&mut self, results: &[HarvestResult], now: u64) {
        for (id, result) in results {
            match result {
                Ok(_) => self.record(*id, now, None),
                Err(e) => self.record_failure(*id, now, format!("{e:#}"), rate_limit(e)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::ProviderSettings;

    const HOUR: u64 = 3600;

    fn cfg() -> ProvidersConfig {
        let mut  cfg = ProvidersConfig {
            schedule: ScheduleConfig {
                enabled: true,
                interval: Interval {
                    every: 1,
                    unit: IntervalUnit::Hours,
                }
            },
            ..Default::default()
        };
        cfg.settings.insert(
            "bing".into(),
            ProviderSettings {
                enabled: true,
                ..Default::default()
            },
        );
        cfg
    }

    fn runs_at(id: ProviderId, last_attempt: u64, failures: u32) -> Runs {
        let mut runs = Runs::default();
        runs.providers.insert(
            id.key().to_owned(),
            ProviderRun {
                last_attempt,
                failures,
                ..Default::default()
            },
        );
        runs
    }

    #[test]
    fn never_checked_is_due() {
        let cfg = cfg();
        assert_eq!(
            Runs::default().check(&cfg, ProviderId::Wallhaven, Trigger::Scheduled, 1000),
            Check::Run
        );
        assert_eq!(
            Runs::default().plan(&cfg, Trigger::Scheduled, 1000).due,
            vec![ProviderId::Bing, ProviderId::Wallhaven]
        );
    }

    #[test]
    fn the_plan_separates_what_runs_from_what_waits() {
        let cfg = cfg();
        let runs = runs_at(ProviderId::Wallhaven, 10_000, 0);
        let plan = runs.plan(&cfg, Trigger::Scheduled, 10_000 + 600);
        assert_eq!(plan.due, vec![ProviderId::Bing]);
        assert_eq!(
            plan.waiting,
            vec![(ProviderId::Wallhaven, Duration::from_secs(HOUR - 600))]
        );
    }

    #[test]
    fn waits_for_the_interval() {
        let cfg = cfg();
        let runs = runs_at(ProviderId::Wallhaven, 10_000, 0);
        assert_eq!(
            runs.check(
                &cfg,
                ProviderId::Wallhaven,
                Trigger::Scheduled,
                10_000 + 600
            ),
            Check::Wait(Duration::from_secs(HOUR - 600))
        );
        assert_eq!(
            runs.check(
                &cfg,
                ProviderId::Wallhaven,
                Trigger::Scheduled,
                10_000 + HOUR
            ),
            Check::Run
        );
    }

    #[test]
    fn a_short_interval_is_raised_to_the_providers_minimum() {
        let mut cfg = cfg();
        cfg.settings.get_mut("bing").unwrap().interval = Some(Interval {
            every: 1,
            unit: IntervalUnit::Minutes,
        });
        assert_eq!(
            interval(&cfg, ProviderId::Bing),
            floor(&cfg, ProviderId::Bing)
        );
        assert!(floor(&cfg, ProviderId::Bing) >= Duration::from_secs(HOUR));

        let runs = runs_at(ProviderId::Bing, 10_000, 0);
        assert!(matches!(
            runs.check(&cfg, ProviderId::Bing, Trigger::Scheduled, 10_000 + 600),
            Check::Wait(_)
        ));
    }

    #[test]
    fn a_provider_can_use_its_own_interval() {
        let mut cfg = cfg();
        cfg.settings.get_mut("bing").unwrap().interval = Some(Interval {
            every: 24,
            unit: IntervalUnit::Hours,
        });
        assert_eq!(
            interval(&cfg, ProviderId::Bing),
            Duration::from_secs(24 * HOUR)
        );
        assert_eq!(
            interval(&cfg, ProviderId::Wallhaven),
            Duration::from_secs(HOUR)
        ); // shared one
    }

    #[test]
    fn manual_only_obeys_the_minimum() {
        let cfg = cfg();
        let floor_secs = floor(&cfg, ProviderId::Wallhaven).as_secs();
        let runs = runs_at(ProviderId::Wallhaven, 10_000, 0);
        // 10 minutes later: too early for the schedule, fine for a manual run
        assert!(matches!(
            runs.check(&cfg, ProviderId::Wallhaven, Trigger::Scheduled, 10_600),
            Check::Wait(_)
        ));
        assert_eq!(
            runs.check(
                &cfg,
                ProviderId::Wallhaven,
                Trigger::Manual,
                10_000 + floor_secs
            ),
            Check::Run
        );
        assert!(matches!(
            runs.check(&cfg, ProviderId::Wallhaven, Trigger::Manual, 10_001),
            Check::Wait(_)
        ));
    }

    #[test]
    fn off_when_disabled() {
        let mut cfg = cfg();
        cfg.schedule.enabled = false;
        assert_eq!(
            Runs::default().check(&cfg, ProviderId::Wallhaven, Trigger::Scheduled, 1),
            Check::Off
        );
        assert_eq!(
            Runs::default().check(&cfg, ProviderId::Wallhaven, Trigger::Manual, 1),
            Check::Run
        );
        cfg.settings.get_mut("wallhaven").unwrap().enabled = false;
        assert_eq!(
            Runs::default().check(&cfg, ProviderId::Wallhaven, Trigger::Manual, 1),
            Check::Off
        );
    }

    #[test]
    fn failures_back_off_and_a_success_resets() {
        let mut cfg = cfg();
        cfg.schedule.interval = Interval {
            every: 1,
            unit: IntervalUnit::Minutes,
        }; // raised to the minimum
        let floor = floor(&cfg, ProviderId::Wallhaven);
        assert_eq!(backoff(0, floor), Duration::ZERO);
        assert_eq!(backoff(1, floor), floor * 2);
        assert_eq!(backoff(3, floor), floor * 8);
        assert_eq!(backoff(40, floor), MAX_BACKOFF); // capped, no overflow

        let mut runs = Runs::default();
        runs.record(ProviderId::Wallhaven, 10_000, Some("boom".into()));
        assert_eq!(runs.get(ProviderId::Wallhaven).unwrap().failures, 1);
        assert!(matches!(
            runs.check(
                &cfg,
                ProviderId::Wallhaven,
                Trigger::Scheduled,
                10_000 + floor.as_secs()
            ),
            Check::Wait(_)
        ));
        runs.record(ProviderId::Wallhaven, 20_000, None);
        let run = runs.get(ProviderId::Wallhaven).unwrap();
        assert_eq!(
            (run.failures, run.last_success, run.last_error.clone()),
            (0, 20_000, None)
        );
    }

    #[test]
    fn a_clock_that_went_backwards_doesnt_freeze_a_provider() {
        let cfg = cfg();
        let runs = runs_at(ProviderId::Wallhaven, 1_000_000, 0);
        assert!(matches!(
            runs.check(&cfg, ProviderId::Wallhaven, Trigger::Scheduled, 500),
            Check::Wait(d) if d <= interval(&cfg, ProviderId::Wallhaven)
        ));
    }

    #[test]
    fn a_rate_limit_blocks_checks_until_the_service_says_so() {
        let mut cfg = cfg();
        cfg.schedule.interval = Interval {
            every: 1,
            unit: IntervalUnit::Minutes,
        }; // would otherwise be quick
        let mut runs = Runs::default();
        let limit = RateLimited {
            retry_after: Some(Duration::from_secs(2 * HOUR)),
        };
        runs.record_failure(
            ProviderId::Wallhaven,
            10_000,
            "rate limited".into(),
            Some(&limit),
        );

        let wait = |trigger, now| runs.check(&cfg, ProviderId::Wallhaven, trigger, now);
        assert_eq!(
            wait(Trigger::Scheduled, 10_000 + HOUR),
            Check::Wait(Duration::from_secs(HOUR))
        );
        assert_eq!(
            wait(Trigger::Manual, 10_000 + HOUR),
            Check::Wait(Duration::from_secs(HOUR))
        ); // manual too
        assert_eq!(wait(Trigger::Scheduled, 10_000 + 2 * HOUR), Check::Run);
        assert!(
            runs.describe(&cfg, ProviderId::Wallhaven, 10_000 + HOUR)
                .starts_with("Rate limited by the service · next check in 1h")
        );
    }

    #[test]
    fn a_rate_limit_without_a_wait_backs_off_and_a_success_clears_it() {
        let mut runs = Runs::default();
        let limit = RateLimited { retry_after: None };
        runs.record_failure(ProviderId::Wallhaven, 1_000, "x".into(), Some(&limit));
        let first = runs.get(ProviderId::Wallhaven).unwrap().not_before - 1_000;
        runs.record_failure(ProviderId::Wallhaven, 1_000, "x".into(), Some(&limit));
        let second = runs.get(ProviderId::Wallhaven).unwrap().not_before - 1_000;
        assert!(first >= DEFAULT_RATE_LIMIT_WAIT.as_secs());
        assert_eq!(second, first * 2);

        runs.record(ProviderId::Wallhaven, 5_000, None);
        assert_eq!(runs.get(ProviderId::Wallhaven).unwrap().not_before, 0);
    }

    #[test]
    fn an_absurd_retry_after_is_capped() {
        let mut runs = Runs::default();
        let limit = RateLimited {
            retry_after: Some(Duration::from_secs(30 * 86_400)),
        };
        runs.record_failure(ProviderId::Bing, 1_000, "x".into(), Some(&limit));
        assert_eq!(
            runs.get(ProviderId::Bing).unwrap().not_before,
            1_000 + MAX_RETRY_AFTER.as_secs()
        );
    }

    #[test]
    fn an_old_run_log_without_not_before_still_loads() {
        let old = "[providers.bing]\nlast_attempt = 5\nlast_success = 5\nfailures = 0\n";
        let runs: Runs = toml::from_str(old).unwrap();
        assert_eq!(runs.get(ProviderId::Bing).unwrap().not_before, 0);
    }

    #[test]
    fn durations_read_naturally() {
        crate::i18n::english();
        let secs = Duration::from_secs;
        assert_eq!(fmt_duration(secs(45)), "45s");
        assert_eq!(fmt_duration(secs(600)), "10m");
        assert_eq!(fmt_duration(secs(6 * 3600)), "6h");
        assert_eq!(fmt_duration(secs(3 * 3600 + 12 * 60 + 40)), "3h 12m");
        assert_eq!(fmt_duration(secs(26 * 3600)), "1d 2h");
        assert_eq!(fmt_duration(secs(2 * 86_400)), "2d");
    }

    #[test]
    fn status_text() {
        crate::i18n::english();
        let mut cfg = cfg();
        let mut runs = Runs::default();
        assert_eq!(runs.describe(&cfg, ProviderId::Wallhaven, 1000), "Due now");

        runs.record(ProviderId::Wallhaven, 10_000, None);
        assert_eq!(
            runs.describe(&cfg, ProviderId::Wallhaven, 10_000 + 600),
            "Next check in 50m · last check 10m ago"
        );

        runs.record(ProviderId::Wallhaven, 20_000, Some("offline".into()));
        assert!(
            runs.describe(&cfg, ProviderId::Wallhaven, 20_100)
                .ends_with("last check failed: offline")
        );

        cfg.schedule.enabled = false;
        assert!(
            runs.describe(&cfg, ProviderId::Wallhaven, 20_100)
                .starts_with("Automatic checks are off")
        );
        cfg.settings.get_mut("wallhaven").unwrap().enabled = false;
        assert_eq!(
            runs.describe(&cfg, ProviderId::Wallhaven, 20_100),
            "Disabled"
        );
    }

    #[test]
    fn runs_round_trip_through_toml() {
        let mut runs = Runs::default();
        runs.record(ProviderId::Bing, 123, Some("oops".into()));
        let back: Runs = toml::from_str(&toml::to_string_pretty(&runs).unwrap()).unwrap();
        assert_eq!(
            back.get(ProviderId::Bing).unwrap().last_error.as_deref(),
            Some("oops")
        );
    }
}
