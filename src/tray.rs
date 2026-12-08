// src/tray.rs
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

use slint::{ComponentHandle, Weak};

use crate::{AppTray, MainWindow};

pub fn setup(tray: &AppTray, window: &MainWindow) {
    tray.set_icon_size(if cfg!(target_os = "windows") { 32 } else { 64 });

    let weak = window.as_weak();
    tray.on_tray_clicked({
        let weak = weak.clone();
        move || show_window(&weak, -1)
    });
    tray.on_open_tab(move |tab| show_window(&weak, tab));
    tray.on_quit(|| {
        let _ = slint::quit_event_loop();
    });
}

/// Show the window, optionally switching tab (-1 keeps the current tab).
fn show_window(weak: &Weak<MainWindow>, tab: i32) {
    if let Some(w) = weak.upgrade() {
        if tab >= 0 {
            w.set_current_tab(tab);
        }
        let _ = w.show();
    }
}

/// Whether anything on this desktop will actually display a tray icon.
///
/// On Linux and the BSDs Slint reports success from `show()` even when no
/// StatusNotifier host is running, and the icon just never appears. So ask the
/// session bus for the same watcher Slint's tray needs.
#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
pub fn host_available() -> bool {
    zbus::block_on(async {
        let Ok(bus) = zbus::Connection::session().await else {
            return false;
        };
        let Ok(dbus) = zbus::fdo::DBusProxy::new(&bus).await else {
            return false;
        };
        dbus.name_has_owner("org.kde.StatusNotifierWatcher".try_into().unwrap())
            .await
            .unwrap_or(false)
    })
}

/// Windows and macOS always have a tray; a failure to show the icon is
/// reported by `show()`.
#[cfg(not(all(unix, not(target_vendor = "apple"), not(target_os = "android"))))]
pub fn host_available() -> bool {
    true
}
