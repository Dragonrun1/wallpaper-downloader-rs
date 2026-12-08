// src/main.rs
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

use std::sync::{Arc, Mutex};

mod background;
mod changer;
mod changer_tab;
mod config;
mod directories;
mod directories_tab;
mod files;
mod general_tab;
mod help_tab;
mod i18n;
mod interval;
mod library;
mod lifecycle;
mod media;
mod providers;
mod providers_tab;
mod saver;
mod screens;
mod state_file;
mod tray;
mod wallpapers;
mod wallpapers_tab;
mod window_state;

use crate::{config::Config, library::Library, saver::Saver};

po_bundle::include_translations!();
slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let first_run = !Config::file_exists();
    let cfg = Config::load();
    let general_cfg = cfg.general.clone();
    let changer_cfg = cfg.changer.clone();
    let dirs_cfg = cfg.directories.clone();
    let providers_cfg = cfg.providers.clone();
    let view = window_state::ViewState::load();

    let window = MainWindow::new()?;
    window_state::restore(&window, &view);
    let tray = AppTray::new()?;
    let saver = Saver::new(&window, cfg, view.clone());

    help_tab::setup(&window, first_run);
    if first_run {
        // Start on the Help tab, and have the config file made soon so the
        // next start is not a first run again.
        window.set_current_tab(window.get_help_tab());
        saver.mark_dirty();
    }

    tray::setup(&tray, &window);
    general_tab::setup(&window, &tray, &saver, &general_cfg);
    let changer = changer_tab::setup(&window, &tray, &saver, &changer_cfg);
    directories_tab::setup(&window, &saver, &dirs_cfg);
    providers_tab::setup(&window, &saver, &providers_cfg);
    let background = background::setup(&window, &tray, &saver);
    let library = background.as_ref().map_or_else(
        || Arc::new(Mutex::new(Library::load())),
        |b| b.library.clone(),
    );
    wallpapers_tab::setup(&window, &saver, library.clone(), changer, &view.gallery);
    directories_tab::wire_move_favorites(&window, &library);
    let _minimize_watcher = lifecycle::install(&window, &saver);

    i18n::install(&window);
    general_tab::show_initial(&window, &tray, &saver, &general_cfg)?;
    let result = slint::run_event_loop();
    saver.flush(); // Covers quitting from the tray menu
    files::flush_all(); // The library and the run log are written in the background
    result
}
