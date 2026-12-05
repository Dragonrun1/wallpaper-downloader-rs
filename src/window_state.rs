//! How the app was left, so it comes back the same: the main window's place,
//! size and tab, and how the gallery was set up.
//!
//! This is remembered, not chosen, so it is kept with the rest of what the app
//! remembers, in the `[view]` table of `state.toml`, and not in the settings.

use std::{cell::RefCell, rc::Rc, time::Duration};

use serde::{Deserialize, Serialize};
use slint::{ComponentHandle, LogicalSize, PhysicalPosition, Timer, TimerMode, Weak};

use crate::{
    MainWindow, SortOrder, WallpapersState,
    screens::{self, Screen},
    state_file,
    wallpapers::gallery::DEFAULT_PAGE_SIZE_INDEX,
};

/// Where this lives in `state.toml`.
const SECTION: &str = "view";

/// How often the window is looked at.
const POLL: Duration = Duration::from_secs(1);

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
    pub sort_order: SortOrder,
    pub favorites_only: bool,
    pub page_size_index: i32,
}

impl Default for GalleryView {
    fn default() -> Self {
        Self {
            sort_order: SortOrder::NewestFirst,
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

    fn save(&self) {
        if let Err(e) = state_file::save(SECTION, self) {
            eprintln!("Could not save the window state: {e}");
        }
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
        grab_x >= s.x && grab_x < s.x + s.width as i32 && grab_y >= s.y && grab_y < s.y + s.height as i32
    });

    Fitted {
        width: bounds.width.clamp(min_width, widest.max(min_width)),
        height: bounds.height.clamp(min_height, tallest.max(min_height)),
        position: reachable.then_some((bounds.x, bounds.y)),
    }
}

/// What to remember about the window right now. While it is hidden, minimized
/// or maximized, the last normal place is kept.
fn capture(window: &MainWindow, before: &ViewState) -> ViewState {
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

/// Decides when a change is worth writing: once it has stayed the same for a
/// whole poll, so dragging the window doesn't write at every step.
struct Tracked {
    saved: ViewState,
    seen: ViewState,
}

impl Tracked {
    fn observe(&mut self, current: ViewState, now: bool) -> Option<ViewState> {
        let settled = current == self.seen;
        self.seen = current;
        if self.seen != self.saved && (settled || now) {
            self.saved = self.seen.clone();
            return Some(self.saved.clone());
        }
        None
    }
}

/// Keeps watching the window. Keep it alive for as long as the app runs.
pub struct Remember {
    window: Weak<MainWindow>,
    tracked: Rc<RefCell<Tracked>>,
    _timer: Timer,
}

/// Start remembering the window, the tab and the gallery set-up, starting
/// from what was loaded.
pub fn install(window: &MainWindow, initial: ViewState) -> Remember {
    let tracked = Rc::new(RefCell::new(Tracked { saved: initial.clone(), seen: initial }));
    let timer = Timer::default();
    timer.start(TimerMode::Repeated, POLL, {
        let (weak, tracked) = (window.as_weak(), tracked.clone());
        move || check(&weak, &tracked, false)
    });
    Remember { window: window.as_weak(), tracked, _timer: timer }
}

impl Remember {
    /// Save now if anything changed since the last save. Call when the app ends.
    pub fn save_now(&self) {
        check(&self.window, &self.tracked, true);
    }
}

fn check(window: &Weak<MainWindow>, tracked: &Rc<RefCell<Tracked>>, now: bool) {
    let Some(window) = window.upgrade() else { return };
    let mut tracked = tracked.borrow_mut();
    let current = capture(&window, &tracked.seen);
    if let Some(state) = tracked.observe(current, now) {
        state.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(x: i32, y: i32, width: u32, height: u32) -> Screen {
        Screen { name: format!("S{x}"), x, y, width, height, primary: x == 0 }
    }

    fn bounds(x: i32, y: i32, width: u32, height: u32) -> Bounds {
        Bounds { x, y, width, height }
    }

    #[test]
    fn a_window_that_is_on_a_screen_comes_back_as_it_was() {
        let fitted = fit_to_screens(&bounds(100, 80, 900, 700), &[screen(0, 0, 1920, 1080)]);
        assert_eq!(fitted, Fitted { width: 900, height: 700, position: Some((100, 80)) });
    }

    #[test]
    fn a_window_left_on_an_unplugged_monitor_is_placed_by_the_system() {
        let only_one = [screen(0, 0, 1920, 1080)];
        let fitted = fit_to_screens(&bounds(2500, 100, 900, 700), &only_one);
        assert_eq!(fitted.position, None);
        assert_eq!((fitted.width, fitted.height), (900, 700), "the size is still kept");
    }

    #[test]
    fn a_second_monitor_to_the_left_counts() {
        let both = [screen(0, 0, 1920, 1080), screen(-1280, 0, 1280, 1024)];
        assert_eq!(fit_to_screens(&bounds(-1200, 50, 800, 600), &both).position, Some((-1200, 50)));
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
        assert_eq!(fitted, Fitted { width: 800, height: 600, position: Some((-500, -500)) });
    }

    #[test]
    fn the_state_survives_being_saved_and_an_old_file_still_loads() {
        let state = ViewState {
            window: WindowPlacement { bounds: Some(bounds(10, 20, 800, 600)), maximized: true },
            tab: 4,
            gallery: GalleryView { sort_order: SortOrder::OldestFirst, favorites_only: true, page_size_index: 2 },
        };
        let text = toml::to_string_pretty(&state).unwrap();
        assert_eq!(toml::from_str::<ViewState>(&text).unwrap(), state);
        assert!(text.contains("sort_order = \"oldest_first\""), "{text}");

        let partial: ViewState = toml::from_str("tab = 2\nsomething_new = 1\n").unwrap();
        assert_eq!(partial, ViewState { tab: 2, ..ViewState::default() });
    }

    #[test]
    fn a_change_is_saved_once_it_has_settled_and_not_before() {
        let start = ViewState::default();
        let mut tracked = Tracked { saved: start.clone(), seen: start.clone() };
        let moved = ViewState { tab: 3, ..start.clone() };
        let moved_again = ViewState { tab: 4, ..start.clone() };

        assert_eq!(tracked.observe(start.clone(), false), None, "nothing changed");
        assert_eq!(tracked.observe(moved.clone(), false), None, "still changing");
        assert_eq!(tracked.observe(moved_again.clone(), false), None, "still changing");
        assert_eq!(tracked.observe(moved_again.clone(), false), Some(moved_again.clone()), "settled");
        assert_eq!(tracked.observe(moved_again, false), None, "already saved");
    }

    #[test]
    fn quitting_saves_a_change_that_has_not_settled() {
        let start = ViewState::default();
        let mut tracked = Tracked { saved: start.clone(), seen: start.clone() };
        let changed = ViewState { tab: 5, ..start };
        assert_eq!(tracked.observe(changed.clone(), true), Some(changed));
    }
}
