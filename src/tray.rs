use slint::{ComponentHandle, Weak};

use crate::{AppTray, MainWindow};

pub fn setup(tray: &AppTray, window: &MainWindow) {
    tray.set_icon_size(if cfg!(target_os = "windows") { 32 } else { 64 });

    let weak = window.as_weak();
    tray.on_tray_clicked({
        let weak = weak.clone();
        move || show_window(&weak, -1)
    });
    tray.on_open_tab(move |tab| show_window(&weak, tab));
    tray.on_quit(|| {
        let _ = slint::quit_event_loop();
    });
}

/// Show the window, optionally switching tab (-1 keeps the current tab).
fn show_window(weak: &Weak<MainWindow>, tab: i32) {
    if let Some(w) = weak.upgrade() {
        if tab >= 0 {
            w.set_current_tab(tab);
        }
        let _ = w.show();
    }
}

/// Whether anything on this desktop will actually display a tray icon.
///
/// On Linux and the BSDs Slint reports success from `show()` even when no
/// StatusNotifier host is running, and the icon just never appears. So ask the
/// session bus for the same watcher Slint's tray needs.
#[cfg(all(unix, not(target_vendor = "apple"), not(target_os = "android")))]
pub fn host_available() -> bool {
    zbus::block_on(async {
        let Ok(bus) = zbus::Connection::session().await else {
            return false;
        };
        let Ok(dbus) = zbus::fdo::DBusProxy::new(&bus).await else {
            return false;
        };
        dbus.name_has_owner("org.kde.StatusNotifierWatcher".try_into().unwrap())
            .await
            .unwrap_or(false)
    })
}

/// Windows and macOS always have a tray; a failure to show the icon is
/// reported by `show()`.
#[cfg(not(all(unix, not(target_vendor = "apple"), not(target_os = "android"))))]
pub fn host_available() -> bool {
    true
}
