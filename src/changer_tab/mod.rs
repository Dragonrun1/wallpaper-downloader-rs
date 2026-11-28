// changer_tab/mod.rs
mod screen_map;

use std::{rc::Rc, time::Duration};
use slint::{ComponentHandle, Timer, TimerMode, Weak};

use crate::{
    AppTray, ChangerState, MainWindow,
    changer::{Engine, State},
    config::{ChangeOrder, ChangerConfig, MonitorMode},
    directories::all_changer_dirs,
    saver::Saver,
};

pub use screen_map::ScreenMap;

/// Wire up everything for the Changer tab.
pub fn setup(
    window: &MainWindow,
    tray: &AppTray,
    saver: &Rc<Saver>,
    screens: &Rc<ScreenMap>,
    initial: &ChangerConfig,
) -> Rc<Engine> {
    let engine = Rc::new(Engine::new(State::load()));
    window
        .global::<ChangerState>()
        .set_per_screen_supported(engine.per_screen_supported());

    apply_config(window, initial);
    wire_schedule(window, saver, &engine, screens);
    wire_change_now(window, tray, saver, &engine, screens);

    if initial.restore_on_start {
        schedule_restore(&engine, screens);
    }
    engine
}

/// UI state -> config struct for the Changer tab's own settings.
pub fn read_config(w: &MainWindow) -> ChangerConfig {
    let s = w.global::<ChangerState>();
    ChangerConfig {
        enabled: s.get_auto_change(),
        interval: s.get_interval().max(1) as u32,
        interval_unit: s.get_unit(),
        order: ChangeOrder::from_index(s.get_order_index()),
        monitor_mode: MonitorMode::from_index(s.get_monitor_mode()),
        restore_on_start: s.get_restore_on_start(),
    }
}

/// The folders to pick wallpapers from, as set on the Directories tab.
fn changer_dirs(saver: &Saver) -> Vec<String> {
    all_changer_dirs(&saver.directories())
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect()
}

/// Config struct -> UI state.
fn apply_config(w: &MainWindow, c: &ChangerConfig) {
    let s = w.global::<ChangerState>();
    s.set_auto_change(c.enabled);
    s.set_interval(c.interval.clamp(1, 9999) as i32);
    s.set_unit(c.interval_unit);
    s.set_order_index(c.order.index());
    s.set_monitor_mode(c.monitor_mode.index());
    s.set_restore_on_start(c.restore_on_start);
}

/// Give the desktop a moment to finish logging in before re-applying.
fn schedule_restore(engine: &Rc<Engine>, screens: &Rc<ScreenMap>) {
    let (engine, screens) = (engine.clone(), screens.clone());
    Timer::single_shot(Duration::from_secs(2), move || match engine.restore() {
        Ok(outcome) => screens.set_outcome(&outcome),
        Err(e) => eprintln!("Restore skipped: {e}"),
    });
}

fn wire_schedule(
    window: &MainWindow,
    saver: &Rc<Saver>,
    engine: &Rc<Engine>,
    screens: &Rc<ScreenMap>,
) {
    let timer = Timer::default();
    reschedule(window, saver, &timer, engine, screens); // apply the loaded settings

    let weak = window.as_weak();
    let (saver, engine, screens) = (saver.clone(), engine.clone(), screens.clone());
    window.global::<ChangerState>().on_changed(move || {
        if let Some(w) = weak.upgrade() {
            reschedule(&w, &saver, &timer, &engine, &screens); // takes effect immediately
        }
        saver.mark_dirty();
    });
}

fn reschedule(
    window: &MainWindow,
    saver: &Rc<Saver>,
    timer: &Timer,
    engine: &Rc<Engine>,
    screens: &Rc<ScreenMap>,
) {
    timer.stop();
    let cfg = saver.changer();
    if !cfg.enabled {
        return;
    }
    let weak = window.as_weak();
    let (saver, engine, screens) = (saver.clone(), engine.clone(), screens.clone());
    timer.start(TimerMode::Repeated, cfg.interval_duration(), move || {
        if let Some(w) = weak.upgrade() {
            change_wallpaper(&w, &saver, &engine, &screens);
        }
    });
}

fn wire_change_now(
    window: &MainWindow,
    tray: &AppTray,
    saver: &Rc<Saver>,
    engine: &Rc<Engine>,
    screens: &Rc<ScreenMap>,
) {
    window.global::<ChangerState>().on_change_now(change_now_handler(
        window.as_weak(),
        saver.clone(),
        engine.clone(),
        screens.clone(),
    ));
    tray.on_change_now(change_now_handler(
        window.as_weak(),
        saver.clone(),
        engine.clone(),
        screens.clone(),
    ));
}

fn change_now_handler(
    weak: Weak<MainWindow>,
    saver: Rc<Saver>,
    engine: Rc<Engine>,
    screens: Rc<ScreenMap>,
) -> impl Fn() + 'static {
    move || {
        if let Some(w) = weak.upgrade() {
            change_wallpaper(&w, &saver, &engine, &screens);
        }
    }
}

fn change_wallpaper(w: &MainWindow, saver: &Saver, engine: &Engine, screens: &ScreenMap) {
    let cfg = saver.changer();
    match engine.change(&cfg, &changer_dirs(saver)) {
        Ok(outcome) => {
            w.global::<ChangerState>().set_status("".into());
            screens.set_outcome(&outcome);
        }
        Err(e) => w.global::<ChangerState>().set_status(format!("Error: {e}").into()),
    }
}
