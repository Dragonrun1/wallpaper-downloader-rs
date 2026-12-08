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

use po_bundle::tr;
use std::{
    rc::Rc,
    sync::{Arc, Mutex},
    time::Duration,
};

use slint::{ComponentHandle, Timer, TimerMode, Weak};

use crate::{
    AppTray, MainWindow, ProvidersState,
    library::Library,
    providers::{
        schedule::{Trigger, fmt_duration},
        service::{Service, Start},
    },
    providers_tab::{refresh_status, refresh_texts},
    saver::Saver,
    wallpapers_tab::refresh_gallery,
};

/// Keep this alive for as long as the app runs; it owns the schedule timer.
pub struct Background {
    _timer: Timer,
    /// The library the downloads are recorded in, for the Wallpapers tab.
    pub library: Arc<Mutex<Library>>,
}

/// Starts the provider service: checks whatever is due right away and then
/// once a minute, wires the "Download now" actions (tray and tab), and keeps
/// the tab's status lines fresh.
pub fn setup(window: &MainWindow, tray: &AppTray, saver: &Rc<Saver>) -> Option<Background> {
    let cfg = saver.providers();
    let service = match Service::new(&saver.directories()) {
        Ok(service) => Rc::new(service),
        Err(e) => {
            eprintln!("Providers: could not start the background service: {e:#}");
            return None;
        }
    };

    if cfg.enabled().is_empty() {
        eprintln!("Providers: none enabled");
    }
    for line in service.status_lines(&cfg) {
        eprintln!("Providers: {line}");
    }

    let weak = window.as_weak();
    let manual: Rc<dyn Fn()> = {
        let (weak, service, saver) = (weak.clone(), service.clone(), saver.clone());
        Rc::new(move || run(&weak, &service, &saver, Trigger::Manual))
    };
    tray.on_download_now({
        let manual = manual.clone();
        move || manual()
    });
    window
        .global::<ProvidersState>()
        .on_download_now(move || manual());

    let timer = Timer::default();
    timer.start(TimerMode::Repeated, Duration::from_secs(60), {
        let (weak, service, saver) = (weak.clone(), service.clone(), saver.clone());
        move || {
            run(&weak, &service, &saver, Trigger::Scheduled);
            refresh(&weak, &service, &saver);
        }
    });
    run(&weak, &service, saver, Trigger::Scheduled);
    refresh(&weak, &service, saver);

    // Cards and statuses are text Rust set, so they are set again in the new language.
    crate::i18n::on_language_change({
        let (weak, service, saver) = (weak.clone(), service.clone(), saver.clone());
        move || {
            if let Some(window) = weak.upgrade() {
                refresh_texts(&window);
                window.global::<ProvidersState>().set_run_status("".into());
            }
            refresh(&weak, &service, &saver);
        }
    });

    Some(Background {
        _timer: timer,
        library: service.library(),
    })
}

fn refresh(weak: &Weak<MainWindow>, service: &Service, saver: &Saver) {
    if let Some(window) = weak.upgrade() {
        refresh_status(&window, &service.runs().lock().unwrap(), &saver.providers());
    }
}

fn run(weak: &Weak<MainWindow>, service: &Service, saver: &Saver, trigger: Trigger) {
    let manual = trigger == Trigger::Manual;
    let cfg = saver.providers();
    let dirs = saver.directories();

    // What the background thread needs to report back to the UI
    let (done_weak, done_cfg, runs) = (weak.clone(), cfg.clone(), service.runs());
    let started = service.start(&cfg, &dirs, trigger, move |report| {
        let lines = report.lines();
        for line in &lines {
            eprintln!("Providers: {line}");
        }
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(window) = done_weak.upgrade() {
                let state = window.global::<ProvidersState>();
                state.set_busy(false);
                state.set_run_status(lines.join("\n").into());
                refresh_status(&window, &runs.lock().unwrap(), &done_cfg);
                refresh_gallery(); // a run may have added pictures
            }
        });
    });

    match started {
        Start::Started(ids) => {
            let names: Vec<_> = ids.iter().map(|id| id.label()).collect();
            let text = tr!("Checking {providers}…", providers = names.join(", ")).into_owned();
            eprintln!("Providers: {text}");
            if let Some(window) = weak.upgrade() {
                let state = window.global::<ProvidersState>();
                state.set_busy(true);
                state.set_run_status(text.into());
            }
        }
        // Scheduled ticks stay quiet unless they do something
        Start::Busy if manual => eprintln!("Providers: a check is already running"),
        Start::Nothing { waiting } if manual => {
            let mut lines = Vec::new();
            if waiting.is_empty() {
                lines.push(tr!("Nothing to check: no provider is enabled.").to_owned());
            }
            for (id, wait) in waiting {
                lines.push(
                    tr!(
                        "{provider}: can't check yet, next check allowed in {wait}",
                        provider = id.label(),
                        wait = fmt_duration(wait)
                    )
                    .into_owned(),
                );
            }
            for line in &lines {
                eprintln!("Providers: {line}");
            }
            if let Some(window) = weak.upgrade() {
                window
                    .global::<ProvidersState>()
                    .set_run_status(lines.join("\n").into());
            }
        }
        Start::Busy | Start::Nothing { .. } => {}
    }
}
