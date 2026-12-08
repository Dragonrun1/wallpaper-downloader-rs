// src/window_state.rs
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

//! How the app was left, so it comes back the same: the main window's place,
//! size, and tab, and how the gallery was set up.
//!
//! This is remembered, not chosen, so it is kept with the rest of what the app
//! remembers, in the `[view]` table of `state.toml`, and not in the settings.
//!
//! Nothing watches the window. The `Saver` takes a snapshot (`capture`) each
//! time it flushes (when the window closes, the tab changes, the window is
//! minimized, or the app ends) and writes it if it differs from the last one.

use std::io;

use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, LogicalSize, PhysicalPosition};

use crate::{
    GalleryOrder, MainWindow, WallpapersState,
    screens::{self, Screen},
    state_file,
    wallpapers::gallery::DEFAULT_PAGE_SIZE_INDEX,
};

/// Where this lives in `state.toml`.
const SECTION: &str = "view";

/// The smallest window the layout is made for (see `MainWindow`).
const MIN_SIZE: (u32, u32) = (640, 480);

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewState {
    pub window: WindowPlacement,
    /// The tab that was open, counted from the left.
    pub tab: i32,
    pub gallery: GalleryView,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowPlacement {
    /// Where the window was when it was neither maximized nor full screen, so
    /// un-maximizing goes back to it. `None` until it has been seen.
    pub bounds: Option<Bounds>,
    pub maximized: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bounds {
    /// Top-left corner, in screen pixels.
    pub x: i32,
    pub y: i32,
    /// Size in logical pixels, so it means the same on a screen with a different scale.
    pub width: u32,
    pub height: u32,
}

/// How the Wallpapers tab was set up.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GalleryView {
    pub sort_order: GalleryOrder,
    pub favorites_only: bool,
    pub page_size_index: i32,
}

impl Default for GalleryView {
    fn default() -> Self {
        Self {
            sort_order: GalleryOrder::NewestFirst,
            favorites_only: false,
            page_size_index: DEFAULT_PAGE_SIZE_INDEX as i32,
        }
    }
}

impl ViewState {
    /// Never fails: a missing or broken file gives the defaults.
    pub fn load() -> Self {
        state_file::load(SECTION)
    }

    pub fn save(&self) -> io::Result<()> {
        state_file::save(SECTION, self)
    }
}

/// Put the window back where it was. Call before it is first shown.
pub fn restore(window: &MainWindow, state: &ViewState) {
    window.set_current_tab(state.tab.clamp(0, window.get_tab_count().max(1) - 1));

    let w = window.window();
    if let Some(bounds) = &state.window.bounds {
        let fitted = fit_to_screens(bounds, &screens::detect());
        w.set_size(LogicalSize::new(fitted.width as f32, fitted.height as f32));
        if let Some((x, y)) = fitted.position {
            w.set_position(PhysicalPosition::new(x, y));
        }
    }
    if state.window.maximized {
        w.set_maximized(true);
    }
}

/// A remembered window made safe for the screens that are connected now.
#[derive(Debug, PartialEq, Eq)]
struct Fitted {
    width: u32,
    height: u32,
    /// `None` if the old place is not on any screen (a monitor was unplugged),
    /// so the system picks one.
    position: Option<(i32, i32)>,
}

fn fit_to_screens(bounds: &Bounds, screens: &[Screen]) -> Fitted {
    let (min_width, min_height) = MIN_SIZE;
    let widest = screens.iter().map(|s| s.width).max().unwrap_or(u32::MAX);
    let tallest = screens.iter().map(|s| s.height).max().unwrap_or(u32::MAX);

    // The title bar is what you grab, so some of it has to be on a screen.
    let (grab_x, grab_y) = (bounds.x.saturating_add(40), bounds.y.saturating_add(10));
    let reachable = screens.is_empty()
        || screens.iter().any(|s| {
            grab_x >= s.x
                && grab_x < s.x + s.width as i32
                && grab_y >= s.y
                && grab_y < s.y + s.height as i32
        });

    Fitted {
        width: bounds.width.clamp(min_width, widest.max(min_width)),
        height: bounds.height.clamp(min_height, tallest.max(min_height)),
        position: reachable.then_some((bounds.x, bounds.y)),
    }
}

/// What to remember about the window right now. While it is hidden, minimized
/// or maximized, the last normal place is kept.
pub fn capture(window: &MainWindow, before: &ViewState) -> ViewState {
    let mut state = before.clone();
    state.tab = window.get_current_tab();

    let gallery = window.global::<WallpapersState>();
    state.gallery = GalleryView {
        sort_order: gallery.get_sort_order(),
        favorites_only: gallery.get_favorites_only(),
        page_size_index: gallery.get_page_size_index(),
    };

    let w = window.window();
    if w.is_visible() && !w.is_minimized() {
        state.window.maximized = w.is_maximized();
        if !w.is_maximized() && !w.is_fullscreen() {
            let (size, position, scale) = (w.size(), w.position(), w.scale_factor().max(0.1));
            if size.width > 0 && size.height > 0 {
                state.window.bounds = Some(Bounds {
                    x: position.x,
                    y: position.y,
                    width: (size.width as f32 / scale).round() as u32,
                    height: (size.height as f32 / scale).round() as u32,
                });
            }
        }
    }
    state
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

    fn bounds(x: i32, y: i32, width: u32, height: u32) -> Bounds {
        Bounds {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn a_window_that_is_on_a_screen_comes_back_as_it_was() {
        let fitted = fit_to_screens(&bounds(100, 80, 900, 700), &[screen(0, 0, 1920, 1080)]);
        assert_eq!(
            fitted,
            Fitted {
                width: 900,
                height: 700,
                position: Some((100, 80))
            }
        );
    }

    #[test]
    fn a_window_left_on_an_unplugged_monitor_is_placed_by_the_system() {
        let only_one = [screen(0, 0, 1920, 1080)];
        let fitted = fit_to_screens(&bounds(2500, 100, 900, 700), &only_one);
        assert_eq!(fitted.position, None);
        assert_eq!(
            (fitted.width, fitted.height),
            (900, 700),
            "the size is still kept"
        );
    }

    #[test]
    fn a_second_monitor_to_the_left_counts() {
        let both = [screen(0, 0, 1920, 1080), screen(-1280, 0, 1280, 1024)];
        assert_eq!(
            fit_to_screens(&bounds(-1200, 50, 800, 600), &both).position,
            Some((-1200, 50))
        );
    }

    #[test]
    fn the_size_is_kept_between_the_smallest_window_and_the_biggest_screen() {
        let screens = [screen(0, 0, 1920, 1080)];
        let fitted = fit_to_screens(&bounds(0, 0, 10, 10), &screens);
        assert_eq!((fitted.width, fitted.height), MIN_SIZE);
        let fitted = fit_to_screens(&bounds(0, 0, 9000, 9000), &screens);
        assert_eq!((fitted.width, fitted.height), (1920, 1080));
    }

    #[test]
    fn when_no_screens_can_be_read_the_saved_window_is_trusted() {
        let fitted = fit_to_screens(&bounds(-500, -500, 800, 600), &[]);
        assert_eq!(
            fitted,
            Fitted {
                width: 800,
                height: 600,
                position: Some((-500, -500))
            }
        );
    }

    #[test]
    fn the_state_survives_being_saved_and_an_old_file_still_loads() {
        let state = ViewState {
            window: WindowPlacement {
                bounds: Some(bounds(10, 20, 800, 600)),
                maximized: true,
            },
            tab: 4,
            gallery: GalleryView {
                sort_order: GalleryOrder::OldestFirst,
                favorites_only: true,
                page_size_index: 2,
            },
        };
        let text = toml::to_string_pretty(&state).unwrap();
        assert_eq!(toml::from_str::<ViewState>(&text).unwrap(), state);
        assert!(text.contains("sort_order = \"oldest_first\""), "{text}");

        let partial: ViewState = toml::from_str("tab = 2\nsomething_new = 1\n").unwrap();
        assert_eq!(
            partial,
            ViewState {
                tab: 2,
                ..ViewState::default()
            }
        );
    }
}
