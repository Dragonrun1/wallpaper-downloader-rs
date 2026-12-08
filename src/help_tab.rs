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
