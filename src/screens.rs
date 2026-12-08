// src/screens.rs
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

//! The connected screens. The only place that talks to `display_info`, so the
//! changer, the Changer tab's diagram and the providers all see the same data.

use display_info::DisplayInfo;

/// One connected screen, in desktop coordinates (the primary is usually at 0, 0).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub primary: bool,
}

impl From<&DisplayInfo> for Screen {
    fn from(d: &DisplayInfo) -> Self {
        Self {
            name: d.name.clone(),
            x: d.x,
            y: d.y,
            width: d.width,
            height: d.height,
            primary: d.is_primary,
        }
    }
}

/// The screens that are connected right now. Empty if they can't be read.
pub fn detect() -> Vec<Screen> {
    match DisplayInfo::all() {
        Ok(all) => all.iter().map(Screen::from).collect(),
        Err(e) => {
            eprintln!("Could not read display info: {e}");
            Vec::new()
        }
    }
}

/// The rectangle that all the screens together cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    /// Top-left corner, in desktop coordinates.
    pub x: i32,
    pub y: i32,
    /// Never less than 1, so it is safe to divide by.
    pub width: i32,
    pub height: i32,
}

pub fn bounds(screens: &[Screen]) -> Bounds {
    let min_x = screens.iter().map(|s| s.x).min().unwrap_or(0);
    let min_y = screens.iter().map(|s| s.y).min().unwrap_or(0);
    let max_x = screens
        .iter()
        .map(|s| s.x + s.width as i32)
        .max()
        .unwrap_or(min_x);
    let max_y = screens
        .iter()
        .map(|s| s.y + s.height as i32)
        .max()
        .unwrap_or(min_y);
    Bounds {
        x: min_x,
        y: min_y,
        width: (max_x - min_x).max(1),
        height: (max_y - min_y).max(1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(x: i32, y: i32, width: u32, height: u32) -> Screen {
        Screen {
            name: format!("S{x}"),
            x,
            y,
            width,
            height,
            primary: x == 0,
        }
    }

    #[test]
    fn no_screens_still_have_a_usable_size() {
        let b = bounds(&[]);
        assert_eq!((b.x, b.y, b.width, b.height), (0, 0, 1, 1));
    }

    #[test]
    fn side_by_side_screens_are_measured_together() {
        let b = bounds(&[screen(0, 0, 1920, 1080), screen(1920, 0, 1280, 1024)]);
        assert_eq!((b.x, b.y, b.width, b.height), (0, 0, 3200, 1080));
    }

    #[test]
    fn a_screen_left_of_the_primary_moves_the_origin() {
        let b = bounds(&[screen(0, 0, 1920, 1080), screen(-1280, 56, 1280, 1024)]);
        assert_eq!((b.x, b.y, b.width, b.height), (-1280, 0, 3200, 1080));
    }
}
