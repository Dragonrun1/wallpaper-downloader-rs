// general_tab.rs

use std::rc::Rc;

use slint::ComponentHandle;

use crate::{GeneralState, MainWindow, Translations, config::GeneralConfig, saver::Saver};

pub fn read_config(window: &MainWindow) -> GeneralConfig {
    let state = window.global::<GeneralState>();
    GeneralConfig { language: state.get_language() }
}

pub fn setup(window: &MainWindow, saver: &Rc<Saver>, cfg: &GeneralConfig) {
    let state = window.global::<GeneralState>();
    state.set_language(cfg.language);
    // The window exists by now, which `select_bundled_translation` needs. This
    // also overrides the system language Slint picks on its own at startup.
    apply_language(cfg.language);

    let weak = window.as_weak();
    let saver = Rc::downgrade(saver);
    state.on_language_changed(move || {
        if let Some(w) = weak.upgrade() {
            apply_language(w.global::<GeneralState>().get_language());
        }
        if let Some(saver) = saver.upgrade() {
            saver.mark_dirty();
        }
    });
}

/// Switch every `@tr` string in the UI to `language`, right away.
fn apply_language(language: Translations) {
    if let Err(e) = slint::select_bundled_translation(language.locale()) {
        eprintln!("Could not switch the display language to \"{}\": {e}", language.locale());
    }
}
