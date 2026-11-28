// general_tab.rs

use slint::ComponentHandle;
use std::rc::Rc;

use crate::{
    GeneralState, MainWindow,
    config::GeneralConfig,
    saver::Saver};

pub fn read_config(window: &MainWindow) -> GeneralConfig {
    let state = window.global::<GeneralState>();
    GeneralConfig {
        language: state.get_current_language(),
    }
}

pub fn setup(window: &MainWindow, saver: &Rc<Saver>, cfg: &GeneralConfig) {
    let state = window.global::<GeneralState>();
    state.set_current_language(cfg.language);

    let saver_weak = Rc::downgrade(saver);
    state.on_language_selected(move |lang| {
        slint::update_all_translations();
        if let Some(saver) = saver_weak.upgrade() {
            saver.mark_dirty();
        }
    });
}
