// src/general_tab.rs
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

use std::rc::Rc;

use slint::{ComponentHandle, PlatformError};

use crate::{
    AppTray, GeneralState, MainWindow, Translations, TrayProblem, config::GeneralConfig,
    saver::Saver, tray,
};

pub fn read_config(window: &MainWindow) -> GeneralConfig {
    let state = window.global::<GeneralState>();
    GeneralConfig {
        language: state.get_language(),
        start_minimized: state.get_start_minimized(),
        show_tray_icon: state.get_show_tray_icon(),
    }
}

pub fn setup(window: &MainWindow, tray: &AppTray, saver: &Rc<Saver>, cfg: &GeneralConfig) {
    let state = window.global::<GeneralState>();
    state.set_language(cfg.language);
    state.set_start_minimized(cfg.start_minimized);
    state.set_show_tray_icon(cfg.show_tray_icon);
    // The window exists by now, which `select_bundled_translation` needs. This
    // also overrides the system language Slint picks on its own at startup.
    apply_language(cfg.language);

    let weak = window.as_weak();
    let saver_weak = Rc::downgrade(saver);
    state.on_language_changed(move || {
        if let Some(w) = weak.upgrade() {
            apply_language(w.global::<GeneralState>().get_language());
        }
        if let Some(saver) = saver_weak.upgrade() {
            saver.mark_dirty();
        }
    });

    let weak = window.as_weak();
    let tray_weak = tray.as_weak();
    let saver_weak = Rc::downgrade(saver);
    state.on_changed(move || {
        if let (Some(w), Some(tray)) = (weak.upgrade(), tray_weak.upgrade()) {
            let state = w.global::<GeneralState>();
            if !state.get_show_tray_icon() {
                hide_tray(&tray);
                state.set_tray_problem(TrayProblem::None);
            } else if !show_tray(&state, &tray) {
                // Show the checkbox as it really is.
                state.set_show_tray_icon(false);
            }
        }
        if let Some(saver) = saver_weak.upgrade() {
            saver.mark_dirty();
        }
    });
}

/// Show what the settings ask for at startup: the tray icon, and the window
/// unless the app should start minimized to the tray. If the icon can't be
/// shown, the window is shown anyway and "Start minimized" is turned off, so
/// the app is never left running with nothing on screen.
pub fn show_initial(
    window: &MainWindow,
    tray: &AppTray,
    saver: &Saver,
    cfg: &GeneralConfig,
) -> Result<(), PlatformError> {
    let state = window.global::<GeneralState>();
    let tray_shown = cfg.show_tray_icon && show_tray(&state, tray);

    let hide_window = cfg.start_hidden() && tray_shown;
    if cfg.start_hidden() && !tray_shown {
        state.set_start_minimized(false);
        state.set_start_minimized_turned_off(true);
        saver.mark_dirty();
    }
    if !hide_window {
        window.show()?;
    }
    Ok(())
}

/// Switch every translated text in the app to `language`, right away.
fn apply_language(language: Translations) {
    crate::i18n::set_language(language);
}

/// Show the tray icon. If that can't be done, record why for the General tab
/// and return false. The icon is not shown at all when no tray host exists, so
/// Slint treats it as hidden and closing the window quits the app instead of
/// leaving it running unseen.
fn show_tray(state: &GeneralState<'_>, tray: &AppTray) -> bool {
    let problem = if !tray::host_available() {
        Some((TrayProblem::NoHost, String::new()))
    } else {
        tray.show()
            .err()
            .map(|e| (TrayProblem::Failed, e.to_string()))
    };
    match problem {
        None => {
            state.set_tray_problem(TrayProblem::None);
            true
        }
        Some((problem, detail)) => {
            eprintln!("The tray icon can't be shown ({problem:?}): {detail}");
            state.set_tray_problem(problem);
            state.set_tray_detail(detail.into());
            false
        }
    }
}

/// With no icon and no window the app ends, so closing the window then quits
/// instead of hiding it.
fn hide_tray(tray: &AppTray) {
    if let Err(e) = tray.hide() {
        eprintln!("Could not hide the tray icon: {e}");
    }
}
