//! Switching the display language.
//!
//! Text written in `.slint` files follows the language by itself.
//! Text that Rust has already put into a property
//! (a status line, a card's labels, a gallery row)
//! keeps the language it was made in, so each tab registers a
//! function here that sets its text again when the language changes.

use std::cell::RefCell;

use crate::Translations;

thread_local! {
    // Only the UI thread registers and runs these, so they need not be `Send`.
    static REFRESHERS: RefCell<Vec<Box<dyn Fn()>>> = const { RefCell::new(Vec::new()) };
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
pub fn install() {
    po_bundle::on_change(|_| {
        let _ = slint::invoke_from_event_loop(run_refreshers);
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
