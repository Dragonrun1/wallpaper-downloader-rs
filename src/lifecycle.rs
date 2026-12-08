// src/lifecycle.rs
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

use std::{rc::Rc, time::Duration};

use slint::{CloseRequestResponse, ComponentHandle, Timer, TimerMode};

use crate::{MainWindow, saver::Saver};

/// Flush pending changes on window close, tab switch and minimize.
/// The returned timer polls for minimize, so keep it alive.
pub fn install(window: &MainWindow, saver: &Rc<Saver>) -> Timer {
    window.window().on_close_requested({
        let saver = saver.clone();
        move || {
            saver.flush();
            CloseRequestResponse::HideWindow
        }
    });
    window.on_tab_changed({
        let saver = saver.clone();
        move || saver.flush()
    });
    watch_minimize(window, saver)
}

fn watch_minimize(window: &MainWindow, saver: &Rc<Saver>) -> Timer {
    let timer = Timer::default();
    let weak = window.as_weak();
    let saver = saver.clone();
    let mut was_minimized = false;
    timer.start(TimerMode::Repeated, Duration::from_millis(500), move || {
        let Some(w) = weak.upgrade() else { return };
        let now = w.window().is_minimized();
        if now && !was_minimized {
            saver.flush();
        }
        was_minimized = now;
    });
    timer
}
