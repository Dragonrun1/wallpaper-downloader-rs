# README

Wallpaper Downloader keeps your desktop fresh without getting in the way. It runs quietly in the system tray, downloads new wallpapers on a schedule, and changes your background automatically.

* Many sources: Bing Photo of the Day, DeviantArt, Dual Monitor Backgrounds, Wallhaven and WallpaperFusion, each with its own schedule and rate-limit handling.
* Fits your setup: image-size filtering based on your actual screens, and options to change every monitor, one monitor, or use one image across all of them.
* You stay in control: keyword searches, forbidden tags, a download folder size limit that never touches your own files, and favorites and blocked images that are remembered.
* Polite to the services it uses: per-provider minimum intervals, backoff after failures, and Retry-After support, so it doesn’t hammer anyone’s servers.
* Light and native: a Rust and Slint app that stays in the tray and uses little memory while idle.

# README

Wallpaper Downloader keeps your desktop fresh without getting in the way.
It runs quietly in the system tray, downloads new wallpapers on a schedule, and changes your background automatically.

* Many sources: Bing Photo of the Day, DeviantArt, Dual Monitor Backgrounds, Wallhaven and WallpaperFusion, each with its own schedule and rate-limit handling.
* Fits your setup: image-size filtering based on your actual screens, and options to change every monitor, one monitor, or use one image across all of them.
* You stay in control: keyword searches, forbidden tags, a download folder size limit that never touches your own files, and favorites and blocked images that are remembered.
* Polite to the services it uses: per-provider minimum intervals, backoff after failures, and Retry-After support, so it doesn’t hammer anyone’s servers.
* Light and native: a Rust and Slint app that stays in the tray and uses little memory while idle.

## Getting Started

1. **Directories:** check the download folder. Everything the app downloads goes there, and the size limit only ever removes pictures the app downloaded itself.
2. **Providers:** switch on the sources you want. Wallhaven works without a key; DeviantArt needs a free client ID and secret from <https://www.deviantart.com/developers>. Add keywords to search for, or forbidden tags to skip pictures that mention them.
3. **Wallpapers:** browse what was downloaded. Click a picture to preview it, set it as your wallpaper, mark it as a favorite, or delete it. A deleted picture is never downloaded again.
4. **Changer:** turn on automatic changing and choose how often and in what order. "Change now" and the tray menu switch right away.
5. **Tray:** closing the window leaves the app running in the system tray so downloads and changes keep happening. The General tab can turn the tray icon off or start the app minimized.

The first time the app runs it opens on the Help tab, which has this same overview.

## Where Things Are Kept

* `config.toml` holds your settings.
* `state.toml` holds what the app remembers between runs: the last wallpapers it set, the window's size and place, and the open tab.
* `library.json` and `runs.toml` hold the record of downloaded pictures and when each source last ran.

On Linux the settings are in `~/.config/wallpaper-downloader-rs/` and the rest in `~/.local/share/wallpaper-downloader-rs/`. Other systems use their own standard config and data folders.
