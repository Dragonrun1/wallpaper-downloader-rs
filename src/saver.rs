// src/saver.rs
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

use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak as RcWeak},
    time::Duration,
};

use slint::{ComponentHandle, Timer, TimerMode, Weak};

use crate::{
    MainWindow, changer_tab,
    config::{ChangerConfig, Config, DirectoriesConfig, ProvidersConfig},
    directories_tab, general_tab, providers_tab,
    window_state::{self, ViewState},
};

const SAVE_DELAY: Duration = Duration::from_secs(10);

/// Owns the in-memory config and writes it to disk after `SAVE_DELAY`
/// of quiet, or immediately on `flush()`. A flush also saves how the window
/// and the gallery are set up, if that has changed.
pub struct Saver {
    window: Weak<MainWindow>,
    cfg: RefCell<Config>,
    /// What was last written to `state.toml`.
    view: RefCell<ViewState>,
    dirty: Cell<bool>,
    timer: Timer,
    this: RcWeak<Saver>,
}

impl Saver {
    pub fn new(window: &MainWindow, cfg: Config, view: ViewState) -> Rc<Self> {
        Rc::new_cyclic(|this| Self {
            window: window.as_weak(),
            cfg: RefCell::new(cfg),
            view: RefCell::new(view),
            dirty: Cell::new(false),
            timer: Timer::default(),
            this: this.clone(),
        })
    }

    /// The changer settings as they are on screen right now.
    pub fn changer(&self) -> ChangerConfig {
        match self.window.upgrade() {
            Some(w) => changer_tab::read_config(&w),
            None => self.cfg.borrow().changer.clone(),
        }
    }

    /// The providers settings as they are on screen right now.
    pub fn providers(&self) -> ProvidersConfig {
        match self.window.upgrade() {
            Some(w) => providers_tab::read_config(&w),
            None => self.cfg.borrow().providers.clone(),
        }
    }

    /// The directories settings as they are on screen right now.
    pub fn directories(&self) -> DirectoriesConfig {
        match self.window.upgrade() {
            Some(w) => directories_tab::read_config(&w),
            None => self.cfg.borrow().directories.clone(),
        }
    }

    /// Something changed: (re)start the countdown.
    pub fn mark_dirty(&self) {
        self.dirty.set(true);
        let this = self.this.clone();
        self.timer
            .start(TimerMode::SingleShot, SAVE_DELAY, move || {
                if let Some(saver) = this.upgrade() {
                    saver.flush();
                }
            });
    }

    /// Save now if anything is pending.
    pub fn flush(&self) {
        self.flush_view();
        self.flush_config();
    }

    /// Nothing tells us when the window moves or is resized, so look at it
    /// now, while it is still there, and write what we see if it is new.
    fn flush_view(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let mut saved = self.view.borrow_mut();
        let current = window_state::capture(&window, &saved);
        if current == *saved {
            return;
        }
        match current.save() {
            Ok(()) => {
                *saved = current;
                eprintln!("Window state saved");
            }
            Err(e) => eprintln!("Could not save the window state: {e}"), // tried again on the next flush
        }
    }

    fn flush_config(&self) {
        if !self.dirty.replace(false) {
            return;
        }
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let mut cfg = self.cfg.borrow_mut();
        // Every tab copies its current UI state into the config here
        cfg.changer = changer_tab::read_config(&window);
        cfg.directories = directories_tab::read_config(&window);
        cfg.general = general_tab::read_config(&window);
        cfg.providers = providers_tab::read_config(&window);
        match cfg.save() {
            Ok(()) => eprintln!("Config saved"),
            Err(e) => {
                eprintln!("Could not save config: {e}");
                self.dirty.set(true); // retry on the next flush
            }
        }
    }
}
