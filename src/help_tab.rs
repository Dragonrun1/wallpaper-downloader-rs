// src/help_tab.rs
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

//! The Help tab: opens its links in the browser, and says whether this is the
//! first run so it can welcome the person.

use slint::ComponentHandle;

use crate::{HelpState, MainWindow};

pub fn setup(window: &MainWindow, first_run: bool) {
    let state = window.global::<HelpState>();
    state.set_first_run(first_run);
    state.on_open_link(|url| {
        if let Err(e) = open::that(url.as_str()) {
            eprintln!("Could not open {url}: {e}");
        }
    });
}
