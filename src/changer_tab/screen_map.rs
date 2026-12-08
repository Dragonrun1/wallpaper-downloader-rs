// src/changer_tab/screen_map.rs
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

use std::{cell::RefCell, path::Path, rc::Rc};

use slint::{ComponentHandle, ModelRc, VecModel, Weak};

use crate::{
    ChangerState, MainWindow, ScreenMapData, ScreenTile,
    changer::Outcome,
    screens::{self, Screen},
};

/// Owns the screen diagram on the Changer tab: the connected screens plus
/// the wallpapers last set on them.
pub struct ScreenMap {
    window: Weak<MainWindow>,
    screens: RefCell<Vec<Screen>>,
    outcome: RefCell<Option<Outcome>>,
}

impl ScreenMap {
    pub fn new(window: &MainWindow) -> Rc<Self> {
        let this = Rc::new(Self {
            window: window.as_weak(),
            screens: RefCell::default(),
            outcome: RefCell::default(),
        });
        this.refresh();

        let handler = this.clone();
        window
            .global::<ChangerState>()
            .on_refresh_screens(move || handler.refresh());
        this
    }

    /// Reread the connected screens.
    pub fn refresh(&self) {
        *self.screens.borrow_mut() = screens::detect();
        self.render();
    }

    /// Show the result of a wallpaper change on the diagram.
    pub fn set_outcome(&self, outcome: &Outcome) {
        *self.outcome.borrow_mut() = Some(outcome.clone());
        self.render();
    }

    fn render(&self) {
        let Some(w) = self.window.upgrade() else {
            return;
        };
        let map = build(&self.screens.borrow(), self.outcome.borrow().as_ref());
        w.global::<ChangerState>().set_screen_map(map);
    }
}

/// What the diagram draws: one tile per screen, positioned relative to the
/// top-left of the whole arrangement, plus the size of that arrangement.
fn build(connected: &[Screen], outcome: Option<&Outcome>) -> ScreenMapData {
    let bounds = screens::bounds(connected);
    let tiles: Vec<ScreenTile> = connected
        .iter()
        .map(|s| ScreenTile {
            name: s.name.as_str().into(),
            x: s.x - bounds.x,
            y: s.y - bounds.y,
            width: s.width as i32,
            height: s.height as i32,
            primary: s.primary,
            wallpaper: outcome
                .and_then(|o| o.wallpaper_for(&s.name))
                .map(file_name)
                .unwrap_or_default()
                .into(),
        })
        .collect();
    ScreenMapData {
        tiles: ModelRc::new(VecModel::from(tiles)),
        width: bounds.width,
        height: bounds.height,
    }
}

fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use slint::Model;

    use super::*;

    fn screen(name: &str, x: i32, primary: bool) -> Screen {
        Screen {
            name: name.into(),
            x,
            y: 0,
            width: 1920,
            height: 1080,
            primary,
        }
    }

    #[test]
    fn tiles_start_at_the_top_left_of_the_arrangement() {
        let map = build(&[screen("L", -1920, false), screen("R", 0, true)], None);
        let tiles: Vec<ScreenTile> = map.tiles.iter().collect();
        assert_eq!((tiles[0].x, tiles[1].x), (0, 1920));
        assert_eq!((map.width, map.height), (3840, 1080));
        assert!(tiles[1].primary);
    }

    #[test]
    fn tiles_show_the_file_name_of_their_wallpaper() {
        let outcome = Outcome {
            by_screen: HashMap::from([("L".to_string(), "/pics/left.jpg".to_string())]),
            shared: Some("/pics/all.jpg".into()),
        };
        let map = build(
            &[screen("L", 0, true), screen("R", 1920, false)],
            Some(&outcome),
        );
        let tiles: Vec<ScreenTile> = map.tiles.iter().collect();
        assert_eq!(tiles[0].wallpaper.as_str(), "left.jpg");
        assert_eq!(tiles[1].wallpaper.as_str(), "all.jpg");
    }
}
