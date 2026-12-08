// changer_tab/mod.rs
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

mod screen_map;

use po_bundle::tr;
use std::{rc::Rc, time::Duration};

use slint::{ComponentHandle, Timer, TimerMode, Weak};

use crate::{
    AppTray, ChangerState, MainWindow,
    changer::{Engine, State},
    config::ChangerConfig,
    directories::all_changer_dirs,
    saver::Saver,
};
use screen_map::ScreenMap;

/// What sets wallpapers, and the diagram of what is on each screen. Every
/// wallpaper change goes through here, so the diagram can't fall out of step
/// with the desktop.
pub struct Changer {
    engine: Engine,
    screens: Rc<ScreenMap>,
}

impl Changer {
    fn new(window: &MainWindow) -> Self {
        Self {
            engine: Engine::new(State::load()),
            screens: ScreenMap::new(window),
        }
    }

    fn per_screen_supported(&self) -> bool {
        self.engine.per_screen_supported()
    }

    /// Put the next picture from `dirs` on the desktop.
    pub fn change(&self, cfg: &ChangerConfig, dirs: &[String]) -> Result<(), String> {
        self.engine
            .change(cfg, dirs)
            .map(|outcome| self.screens.set_outcome(&outcome))
    }

    /// Put back what was on the desktop last time.
    pub fn restore(&self) -> Result<(), String> {
        self.engine
            .restore()
            .map(|outcome| self.screens.set_outcome(&outcome))
    }

    /// Use one particular picture, on the primary screen only or on all of them.
    pub fn set_image(&self, path: &str, primary_only: bool) -> Result<(), String> {
        self.engine
            .set_image(path, primary_only)
            .map(|outcome| self.screens.set_outcome(&outcome))
    }
}

/// Wire up everything for the Changer tab.
pub fn setup(
    window: &MainWindow,
    tray: &AppTray,
    saver: &Rc<Saver>,
    initial: &ChangerConfig,
) -> Rc<Changer> {
    let changer = Rc::new(Changer::new(window));
    window
        .global::<ChangerState>()
        .set_per_screen_supported(changer.per_screen_supported());

    apply_config(window, initial);
    wire_schedule(window, saver, &changer);
    wire_change_now(window, tray, saver, &changer);

    // The status line is text Rust set, so it keeps its language; just clear it.
    crate::i18n::on_language_change({
        let weak = window.as_weak();
        move || {
            if let Some(w) = weak.upgrade() {
                w.global::<ChangerState>().set_status("".into());
            }
        }
    });

    if initial.restore_on_start {
        schedule_restore(&changer);
    }
    changer
}

/// UI state -> config struct for the Changer tab's own settings.
pub fn read_config(w: &MainWindow) -> ChangerConfig {
    let s = w.global::<ChangerState>();
    ChangerConfig {
        enabled: s.get_auto_change(),
        interval: s.get_interval().clamped(),
        order: s.get_order(),
        monitor_mode: s.get_monitor_mode(),
        restore_on_start: s.get_restore_on_start(),
    }
}

/// The folders to pick wallpapers from, as set on the Directories tab.
fn changer_dirs(saver: &Saver) -> Vec<String> {
    all_changer_dirs(&saver.directories())
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

/// Config struct -> UI state.
fn apply_config(w: &MainWindow, c: &ChangerConfig) {
    let s = w.global::<ChangerState>();
    s.set_auto_change(c.enabled);
    s.set_interval(c.interval.clamped());
    s.set_order(c.order);
    s.set_monitor_mode(c.monitor_mode);
    s.set_restore_on_start(c.restore_on_start);
}

/// Give the desktop a moment to finish logging in before re-applying.
fn schedule_restore(changer: &Rc<Changer>) {
    let changer = changer.clone();
    Timer::single_shot(Duration::from_secs(2), move || {
        if let Err(e) = changer.restore() {
            eprintln!("Restore skipped: {e}");
        }
    });
}

fn wire_schedule(window: &MainWindow, saver: &Rc<Saver>, changer: &Rc<Changer>) {
    let timer = Timer::default();
    reschedule(window, saver, &timer, changer); // apply the loaded settings

    let weak = window.as_weak();
    let (saver, changer) = (saver.clone(), changer.clone());
    window.global::<ChangerState>().on_changed(move || {
        if let Some(w) = weak.upgrade() {
            reschedule(&w, &saver, &timer, &changer); // takes effect immediately
        }
        saver.mark_dirty();
    });
}

fn reschedule(window: &MainWindow, saver: &Rc<Saver>, timer: &Timer, changer: &Rc<Changer>) {
    timer.stop();
    let cfg = saver.changer();
    if !cfg.enabled {
        return;
    }
    let weak = window.as_weak();
    let (saver, changer) = (saver.clone(), changer.clone());
    timer.start(TimerMode::Repeated, cfg.interval.duration(), move || {
        if let Some(w) = weak.upgrade() {
            change_wallpaper(&w, &saver, &changer);
        }
    });
}

fn wire_change_now(window: &MainWindow, tray: &AppTray, saver: &Rc<Saver>, changer: &Rc<Changer>) {
    window
        .global::<ChangerState>()
        .on_change_now(change_now_handler(
            window.as_weak(),
            saver.clone(),
            changer.clone(),
        ));
    tray.on_change_now(change_now_handler(
        window.as_weak(),
        saver.clone(),
        changer.clone(),
    ));
}

fn change_now_handler(
    weak: Weak<MainWindow>,
    saver: Rc<Saver>,
    changer: Rc<Changer>,
) -> impl Fn() + 'static {
    move || {
        if let Some(w) = weak.upgrade() {
            change_wallpaper(&w, &saver, &changer);
        }
    }
}

fn change_wallpaper(w: &MainWindow, saver: &Saver, changer: &Changer) {
    let state = w.global::<ChangerState>();
    match changer.change(&saver.changer(), &changer_dirs(saver)) {
        Ok(()) => state.set_status("".into()),
        Err(e) => state.set_status(tr!("Error: {error}", error = e).into_owned().into()),
    }
}
