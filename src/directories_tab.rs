// src/directories_tab.rs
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

//! The Directories tab: fills it from the config, applies edits back, and
//! reads the current directory/storage config out of the UI.

use std::{
    rc::Rc,
    sync::{Arc, Mutex},
    thread,
};

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use crate::config::default_wallpaper_dir;
use crate::{
    DirectoriesState, FavoritesMoveResult, MainWindow,
    config::DirectoriesConfig,
    directories::{MoveTo, move_favorites},
    library::Library,
    saver::Saver,
    wallpapers_tab,
};

fn shared(items: &[String]) -> Vec<SharedString> {
    items
        .iter()
        .map(|s| SharedString::from(s.as_str()))
        .collect()
}

fn pick_folder(starting_dir: &str) -> Option<String> {
    let mut dialog = rfd::FileDialog::new();
    let trimmed = starting_dir.trim();
    if !trimmed.is_empty() {
        dialog = dialog.set_directory(trimmed);
    } else if let Some(default_dir) = default_wallpaper_dir() {
        dialog = dialog.set_directory(default_dir);
    }
    dialog
        .pick_folder()
        .map(|p| p.to_string_lossy().into_owned())
}

fn remove_row<T: Clone + 'static>(model: &VecModel<T>, index: i32) -> bool {
    match usize::try_from(index) {
        Ok(i) if i < model.row_count() => {
            model.remove(i);
            true
        }
        _ => false,
    }
}

/// Everything the tab currently shows, as a config.
pub fn read_config(window: &MainWindow) -> DirectoriesConfig {
    let s = window.global::<DirectoriesState>();
    DirectoriesConfig {
        download_dir: s.get_download_dir().to_string(),
        max_size_mb: s.get_max_size_mb().clamp(0, 1_048_576) as u64,
        is_download_primary: s.get_is_download_primary(),
        changer_dir: s.get_changer_dir().to_string(),
        extra_changer_dirs: s
            .get_extra_changer_dirs()
            .iter()
            .map(|d| d.to_string())
            .collect(),
        separate_favorites_dir: s.get_separate_favorites_dir(),
        favorites_dir: s.get_favorites_dir().to_string(),
    }
}

pub fn setup(window: &MainWindow, saver: &Rc<Saver>, initial: &DirectoriesConfig) {
    let s = window.global::<DirectoriesState>();

    s.set_download_dir(initial.download_dir.as_str().into());
    s.set_max_size_mb(initial.max_size_mb.min(1_048_576) as i32);
    s.set_is_download_primary(initial.is_download_primary);
    s.set_changer_dir(initial.changer_dir.as_str().into());
    s.set_separate_favorites_dir(initial.separate_favorites_dir);
    s.set_favorites_dir(initial.favorites_dir.as_str().into());

    let extra_dirs = Rc::new(VecModel::from(shared(&initial.extra_changer_dirs)));
    s.set_extra_changer_dirs(ModelRc::from(extra_dirs.clone()));

    s.on_changed({
        let saver = saver.clone();
        move || saver.mark_dirty()
    });

    let notify: Rc<dyn Fn()> = {
        let weak = window.as_weak();
        Rc::new(move || {
            if let Some(w) = weak.upgrade() {
                w.global::<DirectoriesState>().invoke_changed();
            }
        })
    };

    wire_pickers(window, &notify);
    wire_extra_dirs(window, &extra_dirs, &notify);
}

/// The two "move my favorites" buttons.
pub fn wire_move_favorites(window: &MainWindow, library: &Arc<Mutex<Library>>) {
    let state = window.global::<DirectoriesState>();

    // The result line is text Rust set, so it keeps its language; just hide it.
    crate::i18n::on_language_change({
        let weak = window.as_weak();
        move || {
            if let Some(w) = weak.upgrade() {
                w.global::<DirectoriesState>()
                    .set_has_favorites_result(false);
            }
        }
    });

    let (weak, lib) = (window.as_weak(), library.clone());
    state.on_move_favorites(move || start_move(&weak, &lib, MoveTo::Favorites));

    let (weak, lib) = (window.as_weak(), library.clone());
    state.on_move_favorites_back(move || start_move(&weak, &lib, MoveTo::Downloads));
}

/// Moves the files on a background thread (a drive to drive move can take some time),
/// then shows what happened and refreshes the gallery.
fn start_move(weak: &slint::Weak<MainWindow>, library: &Arc<Mutex<Library>>, to: MoveTo) {
    let Some(w) = weak.upgrade() else { return };
    let state = w.global::<DirectoriesState>();
    if state.get_moving_favorites() {
        return;
    }
    state.set_moving_favorites(true);
    state.set_has_favorites_result(false);

    // What the tab shows now, which may not be saved yet.
    let cfg = read_config(&w);
    let names: Vec<String> = library
        .lock()
        .unwrap()
        .visible()
        .filter(|e| e.favorite)
        .map(|e| e.file.clone())
        .collect();

    let weak = weak.clone();
    thread::spawn(move || {
        let report = move_favorites(&names, &cfg, to);
        let _ = slint::invoke_from_event_loop(move || {
            let Some(w) = weak.upgrade() else { return };
            let state = w.global::<DirectoriesState>();
            state.set_favorites_result(FavoritesMoveResult {
                moved: report.moved as i32,
                already: report.already as i32,
                missing: report.missing as i32,
                failed: report.failed.len() as i32,
                error: report.failed.first().cloned().unwrap_or_default().into(),
            });
            state.set_has_favorites_result(true);
            state.set_moving_favorites(false);
            wallpapers_tab::refresh_gallery();
        });
    });
}

fn wire_pickers(window: &MainWindow, notify: &Rc<dyn Fn()>) {
    let s = window.global::<DirectoriesState>();

    s.on_browse_download_dir({
        let weak = window.as_weak();
        let notify = notify.clone();
        move || {
            let current = weak
                .upgrade()
                .map(|w| {
                    w.global::<DirectoriesState>()
                        .get_download_dir()
                        .to_string()
                })
                .unwrap_or_default();
            let Some(chosen) = pick_folder(&current) else {
                return;
            };
            if let Some(w) = weak.upgrade() {
                w.global::<DirectoriesState>()
                    .set_download_dir(chosen.into());
                notify();
            }
        }
    });

    s.on_browse_changer_dir({
        let weak = window.as_weak();
        let notify = notify.clone();
        move || {
            let current = weak
                .upgrade()
                .map(|w| w.global::<DirectoriesState>().get_changer_dir().to_string())
                .unwrap_or_default();
            let Some(chosen) = pick_folder(&current) else {
                return;
            };
            if let Some(w) = weak.upgrade() {
                w.global::<DirectoriesState>()
                    .set_changer_dir(chosen.into());
                notify();
            }
        }
    });

    s.on_browse_favorites_dir({
        let weak = window.as_weak();
        let notify = notify.clone();
        move || {
            let current = weak
                .upgrade()
                .map(|w| {
                    w.global::<DirectoriesState>()
                        .get_favorites_dir()
                        .to_string()
                })
                .unwrap_or_default();
            let Some(chosen) = pick_folder(&current) else {
                return;
            };
            if let Some(w) = weak.upgrade() {
                w.global::<DirectoriesState>()
                    .set_favorites_dir(chosen.into());
                notify();
            }
        }
    });
}

fn wire_extra_dirs(
    window: &MainWindow,
    extra_dirs: &Rc<VecModel<SharedString>>,
    notify: &Rc<dyn Fn()>,
) {
    let s = window.global::<DirectoriesState>();

    s.on_add_extra_changer_dir({
        let (model, notify) = (extra_dirs.clone(), notify.clone());
        move || {
            let Some(chosen) = pick_folder("") else {
                return;
            };
            let chosen_shared = SharedString::from(chosen.as_str());
            if !model.iter().any(|d| d == chosen_shared) {
                model.push(chosen_shared);
                notify();
            }
        }
    });

    s.on_browse_extra_changer_dir({
        let (model, notify) = (extra_dirs.clone(), notify.clone());
        move |i| {
            let Ok(idx) = usize::try_from(i) else { return };
            let current = model
                .row_data(idx)
                .map(|s| s.to_string())
                .unwrap_or_default();
            let Some(chosen) = pick_folder(&current) else {
                return;
            };
            if idx < model.row_count() {
                model.set_row_data(idx, chosen.into());
                notify();
            }
        }
    });

    s.on_remove_extra_changer_dir({
        let (model, notify) = (extra_dirs.clone(), notify.clone());
        move |i| {
            if remove_row(&model, i) {
                notify();
            }
        }
    });
}
