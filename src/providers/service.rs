// src/providers/service.rs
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

//! Runs provider checks on a background thread. Knows nothing about the UI:
//! callers hand in a callback and get a `RunReport` back.

use po_bundle::tr;
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use anyhow::{Context, Result};
use tokio::runtime::Runtime;

use super::{
    ProviderId,
    harvest::{HarvestReport, harvest},
    schedule::{self, Check, Runs, Trigger, fmt_duration, now_secs},
    storage::MB,
};
use crate::config::DirectoriesConfig;
use crate::config::ProvidersConfig;
use crate::library::Library;

pub struct Service {
    runtime: Runtime,
    library: Arc<Mutex<Library>>,
    runs: Arc<Mutex<Runs>>,
    busy: Arc<AtomicBool>,
}

/// What `start` did.
#[derive(Debug)]
pub enum Start {
    /// These providers are being checked now.
    Started(Vec<ProviderId>),
    /// Another check is still running.
    Busy,
    /// Nothing may run right now; these are the ones that have to wait.
    Nothing {
        waiting: Vec<(ProviderId, Duration)>,
    },
}

pub struct RunReport {
    pub limit_bytes: u64,
    pub outcome: Result<HarvestReport, String>,
}

/// Clears the busy flag when dropped, even if a task panics.
struct BusyGuard(Arc<AtomicBool>);

impl Drop for BusyGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl Service {
    /// Loads the library and the run log from disk and starts the runtime.
    pub fn new(dirs: &DirectoriesConfig) -> Result<Self> {
        let mut library = Library::load();
        if !dirs.download_dir.is_empty() {
            let dir = PathBuf::from(&dirs.download_dir);
            if library.bind_dir(&dir) {
                eprintln!(
                    "Providers: the download folder changed, starting a fresh library for it"
                );
            }
            let blocked = library.prune(&crate::directories::image_dirs(dirs));
            if blocked > 0 {
                eprintln!(
                    "Providers: {blocked} downloaded wallpaper(s) were deleted by you and won't come back"
                );
            }
            if let Err(e) = library.save() {
                eprintln!("Providers: could not save the library: {e}");
            }
        }
        Self::with_parts(library, Runs::load())
    }

    fn with_parts(library: Library, runs: Runs) -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .context("could not start the background runtime")?;
        Ok(Self {
            runtime,
            library: Arc::new(Mutex::new(library)),
            runs: Arc::new(Mutex::new(runs)),
            busy: Arc::new(AtomicBool::new(false)),
        })
    }

    /// The library, shared with background downloads and the Wallpapers tab.
    pub fn library(&self) -> Arc<Mutex<Library>> {
        self.library.clone()
    }

    /// Shared with background tasks so the UI can describe each provider's status.
    pub fn runs(&self) -> Arc<Mutex<Runs>> {
        self.runs.clone()
    }

    /// One line per enabled provider: its schedule and when it is next due.
    pub fn status_lines(&self, cfg: &ProvidersConfig) -> Vec<String> {
        let runs = self.runs.lock().unwrap();
        let now = now_secs();
        cfg.enabled()
            .into_iter()
            .map(|id| {
                let next = match runs.check(cfg, id, Trigger::Scheduled, now) {
                    Check::Run => "due now".to_owned(),
                    Check::Wait(d) => format!("next check in {}", fmt_duration(d)),
                    Check::Off => "schedule is off".to_owned(),
                };
                format!(
                    "{}: every {} (minimum {}), {next}",
                    id.label(),
                    fmt_duration(schedule::interval(cfg, id)),
                    fmt_duration(schedule::floor(cfg, id)),
                )
            })
            .collect()
    }

    /// Check whichever providers are allowed to run now, in the background.
    /// `on_done` is called from a background thread when the run finishes.
    pub fn start(
        &self,
        cfg: &ProvidersConfig,
        dirs: &DirectoriesConfig,
        trigger: Trigger,
        on_done: impl FnOnce(RunReport) + Send + 'static,
    ) -> Start {
        if self.busy.swap(true, Ordering::SeqCst) {
            return Start::Busy;
        }
        let guard = BusyGuard(self.busy.clone()); // cleared on every path below

        let plan = self.runs.lock().unwrap().plan(cfg, trigger, now_secs());
        if plan.due.is_empty() {
            return Start::Nothing {
                waiting: plan.waiting,
            };
        }
        let due = plan.due;

        let started = due.clone();
        let (cfg, dirs, library, runs) = (
            cfg.clone(),
            dirs.clone(),
            self.library.clone(),
            self.runs.clone(),
        );
        self.runtime.spawn(async move {
            let _guard = guard;
            let outcome = harvest(&cfg, &dirs, library.clone(), &due)
                .await
                .map_err(|e| format!("{e:#}"));

            let now = now_secs();
            {
                let mut runs = runs.lock().unwrap();
                match &outcome {
                    Ok(report) => runs.record_all(&report.results, now),
                    Err(e) => due
                        .iter()
                        .for_each(|&id| runs.record(id, now, Some(e.clone()))),
                }
                if let Err(e) = runs.save() {
                    eprintln!("Providers: could not save the run log: {e}");
                }
            }
            if let Err(e) = library.lock().unwrap().save() {
                eprintln!("Providers: could not save the library: {e}");
            }

            on_done(RunReport {
                limit_bytes: dirs.max_size_mb * MB,
                outcome,
            });
        });
        Start::Started(started)
    }
}

impl RunReport {
    pub fn lines(&self) -> Vec<String> {
        let report = match &self.outcome {
            Ok(report) => report,
            Err(e) => return vec![tr!("the run failed: {error}", error = e).into_owned()],
        };

        let mut lines: Vec<String> = report
            .results
            .iter()
            .map(|(id, result)| match result {
                Ok(Some(e)) => tr!(
                    "{provider}: downloaded {file} ({width}×{height})",
                    provider = id.label(),
                    file = e.file,
                    width = e.wallpaper.width.unwrap_or(0),
                    height = e.wallpaper.height.unwrap_or(0)
                )
                .into_owned(),
                Ok(None) => tr!("{provider}: nothing new", provider = id.label()).into_owned(),
                Err(err) => tr!(
                    "{provider}: failed: {error}",
                    provider = id.label(),
                    error = format!("{err:#}")
                )
                .into_owned(),
            })
            .collect();

        let c = &report.cleanup;
        let (freed, used, limit) = (
            fmt_size(c.freed_bytes),
            fmt_size(c.total_bytes),
            fmt_size(self.limit_bytes),
        );
        match c.deleted.len() {
            0 => {}
            1 => lines.push(
                tr!(
                    "Storage: deleted 1 old file, freed {freed}; downloads now use {used} of {limit}",
                    freed = freed,
                    used = used,
                    limit = limit
                )
                    .into_owned(),
            ),
            count => lines.push(
                tr!(
                    "Storage: deleted {count} old files, freed {freed}; downloads now use {used} of {limit}",
                    count = count,
                    freed = freed,
                    used = used,
                    limit = limit
                )
                    .into_owned(),
            ),
        }
        if c.over_limit {
            lines.push(
                tr!(
                    "Storage: still over the limit ({used} of {limit}); favorites and new downloads are kept",
                    used = used,
                    limit = limit
                )
                    .into_owned(),
            );
        }
        lines
    }
}

pub fn fmt_size(bytes: u64) -> String {
    tr!("size" => "{value} MB", value = format!("{:.1}", bytes as f64 / MB as f64)).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        library::Entry,
        providers::{Wallpaper, storage::Cleanup},
    };

    fn service() -> Service {
        Service::with_parts(Library::default(), Runs::default()).unwrap()
    }

    #[test]
    fn nothing_runs_when_everything_is_disabled() {
        let mut cfg = ProvidersConfig::default();
        let dirs = DirectoriesConfig::default();
        cfg.settings.values_mut().for_each(|s| s.enabled = false);
        let service = service();
        match service.start(&cfg, &dirs, Trigger::Manual, |_| {}) {
            Start::Nothing { waiting } => assert!(waiting.is_empty()),
            other => panic!("unexpected: {other:?}"),
        }
        assert!(
            !service.busy.load(Ordering::SeqCst),
            "busy flag must be released"
        );
    }

    #[test]
    fn a_recent_check_makes_a_manual_run_wait() {
        let cfg = ProvidersConfig::default(); // Wallhaven enabled
        let dirs = DirectoriesConfig::default();
        let service = service();
        service
            .runs
            .lock()
            .unwrap()
            .record(ProviderId::Wallhaven, now_secs(), None);
        match service.start(&cfg, &dirs, Trigger::Manual, |_| {}) {
            Start::Nothing { waiting } => {
                assert_eq!(waiting.len(), 1);
                assert_eq!(waiting[0].0, ProviderId::Wallhaven);
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn only_one_run_at_a_time() {
        let service = service();
        let cfg = ProvidersConfig::default();
        let dirs = DirectoriesConfig::default();
        service.busy.store(true, Ordering::SeqCst);
        assert!(matches!(
            service.start(&cfg, &dirs, Trigger::Scheduled, |_| {}),
            Start::Busy
        ));
    }

    #[test]
    fn status_lines_describe_the_schedule() {
        crate::i18n::english();
        let service = service();
        let cfg = ProvidersConfig::default();
        let lines = service.status_lines(&cfg);
        assert_eq!(lines.len(), 1);
        assert!(
            lines[0].starts_with("Wallhaven: every 6h (minimum 10m)"),
            "{}",
            lines[0]
        );
        assert!(lines[0].ends_with("due now"));
    }

    #[test]
    fn report_lines() {
        crate::i18n::english();
        let mut w = Wallpaper::new(
            ProviderId::Wallhaven,
            "abc",
            "https://example.invalid/x.jpg",
        );
        w.width = Some(2560);
        w.height = Some(1440);
        let entry = Entry {
            wallpaper: w,
            file: "wallhaven_abc.jpg".into(),
            added: 0,
            favorite: false,
            blocked: false,
        };
        let report = RunReport {
            limit_bytes: 256 * MB,
            outcome: Ok(HarvestReport {
                results: vec![
                    (ProviderId::Wallhaven, Ok(Some(entry))),
                    (ProviderId::Bing, Err(anyhow::anyhow!("offline"))),
                ],
                cleanup: Cleanup {
                    deleted: vec!["old.jpg".into()],
                    freed_bytes: 3 * MB,
                    total_bytes: 250 * MB,
                    over_limit: false,
                },
            }),
        };
        let lines = report.lines();
        assert_eq!(
            lines[0],
            "Wallhaven: downloaded wallhaven_abc.jpg (2560×1440)"
        );
        assert_eq!(lines[1], "Bing Photo of the Day: failed: offline");
        assert_eq!(
            lines[2],
            "Storage: deleted 1 old file, freed 3.0 MB; downloads now use 250.0 MB of 256.0 MB"
        );
    }
}
