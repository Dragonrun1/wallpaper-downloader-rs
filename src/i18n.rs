// src/i18n.rs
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

//! Switching the display language.
//!
//! Text written in `.slint` files follows the language by itself.
//! Text that Rust has already put into a property
//! (a status line, a card's labels, a gallery row)
//! keeps the language it was made in, so each tab registers a
//! function here that sets its text again when the language changes.
//!
//! Widgets are not measured again either, so after the refreshes the pages
//! are rebuilt (see `MainWindow.rebuilding`) to fit the new wording.

use std::{cell::RefCell, time::Duration};

use slint::{ComponentHandle, Timer, Weak};

use crate::{MainWindow, Translations};

thread_local! {
    // Only the UI thread registers and runs these, so they need not be `Send`.
    static REFRESHERS: RefCell<Vec<Box<dyn Fn()>>> = const { RefCell::new(Vec::new()) };
    static WINDOW: RefCell<Option<Weak<MainWindow>>> = const { RefCell::new(None) };
}

/// Switch every translated text, in `.slint` files and in Rust, to `language`.
pub fn set_language(language: Translations) {
    po_bundle::set_language(Some(language.locale()));
}

/// Run `refresh` on the UI thread after the language has changed.
pub fn on_language_change(refresh: impl Fn() + 'static) {
    REFRESHERS.with(|r| r.borrow_mut().push(Box::new(refresh)));
}

/// Call once, after every tab has been set up.
pub fn install(window: &MainWindow) {
    WINDOW.with(|w| *w.borrow_mut() = Some(window.as_weak()));
    po_bundle::on_change(|_| {
        let _ = slint::invoke_from_event_loop(language_changed);
    });
}

fn language_changed() {
    run_refreshers();
    rebuild_pages();
}

/// Slint doesn't measure widgets again when their text changes, so a button
/// would keep the width of its old wording. Taking the pages away for a moment
/// and building them again measures everything afresh. All of their data lives
/// in the globals, so nothing is lost but scroll positions and unsent typing.
fn rebuild_pages() {
    let Some(window) = WINDOW.with(|w| w.borrow().as_ref().and_then(Weak::upgrade)) else {
        return;
    };
    window.set_rebuilding(true);
    // Long enough for a frame to be drawn without the pages.
    let weak = window.as_weak();
    Timer::single_shot(Duration::from_millis(50), move || {
        if let Some(window) = weak.upgrade() {
            window.set_rebuilding(false);
        }
    });
}

fn run_refreshers() {
    REFRESHERS.with(|r| r.borrow().iter().for_each(|refresh| refresh()));
}

/// For tests that check the wording of a message.
#[cfg(test)]
pub fn english() {
    po_bundle::set_language(Some("en"));
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, rc::Rc};

    use super::*;

    #[test]
    fn every_registered_refresh_runs_when_the_language_changes() {
        let count = Rc::new(Cell::new(0));
        for _ in 0..2 {
            let count = count.clone();
            on_language_change(move || count.set(count.get() + 1));
        }
        run_refreshers();
        assert_eq!(count.get(), 2);
    }
}
