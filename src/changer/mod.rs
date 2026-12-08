// src/changer/mod.rs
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

//! Changing the desktop wallpaper: which picture, how often, on which screens.
//!
//! Nothing in here knows about the UI. `changer_tab` connects it to the
//! Changer tab, the same way `providers_tab` does for `providers`.

mod engine;
mod images;
mod state;

pub use engine::{Engine, Outcome};
pub use state::State;
