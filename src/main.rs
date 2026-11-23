use slint::ComponentHandle;
use std::sync::{Arc, Mutex};

mod background;
mod changer;
mod changer_tab;
mod config;
mod library;
mod lifecycle;
mod media;
mod providers;
mod providers_tab;
mod saver;
mod tray;
mod wallpapers;
mod wallpapers_tab;
mod directories;
mod directories_tab;

use crate::{
    config::Config,
    changer_tab::Screens,
    library::Library,
    saver::Saver,
};

slint::include_modules!();

fn main() -> Result<(), slint::PlatformError> {
    let window = MainWindow::new()?;
    let tray = AppTray::new()?;

    let cfg = Config::load();
    let changer_cfg = cfg.changer.clone();
    let dirs_cfg = cfg.directories.clone();
    let providers_cfg = cfg.providers.clone();
    let saver = Saver::new(&window, cfg);

    tray::setup(&tray, &window);
    let screens = Screens::new(&window);
    let engine = changer_tab::setup(&window, &tray, &saver, &screens, &changer_cfg);
    directories_tab::setup(&window, &saver, &dirs_cfg);
    providers_tab::setup(&window, &saver, &providers_cfg);    let background = background::setup(&window, &tray, &saver);
    let library = background
        .as_ref()
        .map_or_else(|| Arc::new(Mutex::new(Library::load())), |b| b.library.clone());
    wallpapers_tab::setup(&window, &saver, library, engine, screens.clone());
    let _minimize_watcher = lifecycle::install(&window, &saver);

    window.show()?;
    tray.show()?;
    let result = slint::run_event_loop();
    saver.flush(); // Covers quitting from the tray menu
    result
}
