# README

Wallpaper Downloader keeps your desktop fresh without getting in the way.
It runs quietly in the system tray, downloads new wallpapers on a schedule, and changes your background automatically.

* Many sources: Bing Photo of the Day, DeviantArt, Dual Monitor Backgrounds, Wallhaven and WallpaperFusion, each with its own schedule and rate-limit handling.
* Fits your setup: image-size filtering based on your actual screens, and options to change every monitor, one monitor, or use one image across all of them.
* You stay in control: keyword searches, forbidden tags, a download folder size limit that never touches your own files, and favorites and blocked images that are remembered.
* Polite to the services it uses: per-provider minimum intervals, backoff after failures, and Retry-After support, so it doesn’t hammer anyone’s servers.
* Light and native: a Rust and Slint app that stays in the tray and uses little memory while idle.

## Installing

Download the archive for your system from the [Releases page](https://github.com/Dragonrun1/wallpaper-downloader-rs/releases) and unpack it. The archives are named `wallpaper-downloader-rs-<version>-<system>`:

| System | Ends with |
| --- | --- |
| Windows 10 and 11, 64-bit | `x86_64-pc-windows-msvc.zip` |
| macOS, Apple silicon | `aarch64-apple-darwin.tar.gz` |
| Linux, 64-bit Intel or AMD | `x86_64-unknown-linux-gnu.tar.gz` |
| Linux, 64-bit ARM | `aarch64-unknown-linux-gnu.tar.gz` |

The downloads are built on current systems (Ubuntu 24.04, recent Windows and macOS) and only those are supported. On an older system, or one that isn't listed, [build it from source](#building-from-source).

On Linux there are also native packages: a `.deb` (`wallpaper-downloader-rs_<version>-1_amd64.deb`, or `_arm64.deb` for ARM) for [Debian and Ubuntu](#debian-and-ubuntu), and an `.rpm` (`wallpaper-downloader-rs-<version>-1.x86_64.rpm`, or `.aarch64.rpm`) for [Fedora and openSUSE](#fedora-opensuse-and-other-rpm-distributions). [Arch Linux](#arch-linux) builds from a `PKGBUILD`.

Each release also has a `SHA256SUMS` file. On Linux you can check your download with `sha256sum -c SHA256SUMS --ignore-missing`; on Windows, `Get-FileHash <file>` in PowerShell prints the value to compare by eye.

### Windows

Unpack the zip anywhere and run `wallpaper-downloader-rs.exe`. The app isn't signed yet, so Windows SmartScreen may warn about it: choose **More info**, then **Run anyway**. The tray icon appears in the notification area, possibly under the **^** arrow.

### macOS

Unpack the archive. The app isn't signed or notarized yet, so macOS blocks it the first time. Run this once in Terminal from the folder you unpacked it into, and then start it from there:

```sh
xattr -d com.apple.quarantine wallpaper-downloader-rs
./wallpaper-downloader-rs
```

The icon appears in the menu bar.

### Debian and Ubuntu

Download the `.deb` for your processor and install it, which also installs the libraries it needs:

```sh
sudo apt install ./wallpaper-downloader-rs_<version>-1_amd64.deb
```

The app then appears in your application menu with its icon. To remove it, run `sudo apt remove wallpaper-downloader-rs`. The package is built on Ubuntu 24.04, so it needs Ubuntu 24.04 or newer, Debian 13 or newer, or a distribution based on one of those, such as Linux Mint 22. On anything older, build it from source.

### Fedora, openSUSE and other RPM distributions

Download the `.rpm` for your processor and install it:

```sh
# Fedora, RHEL and relatives
sudo dnf install ./wallpaper-downloader-rs-<version>-1.x86_64.rpm

# openSUSE (the package isn't signed)
sudo zypper install --allow-unsigned-rpm ./wallpaper-downloader-rs-<version>-1.x86_64.rpm
```

The libraries it needs are installed with it. The package is built on Ubuntu 24.04, so it needs a distribution with glibc 2.39 or newer, for example Fedora 40 or newer or openSUSE Tumbleweed. On an older one, build it from source. To remove it, use `sudo dnf remove wallpaper-downloader-rs` or `sudo zypper remove wallpaper-downloader-rs`.

### Arch Linux

There is a `PKGBUILD` in `packaging/arch/` that builds the tagged release from source:

```sh
git clone https://github.com/Dragonrun1/wallpaper-downloader-rs.git
cd wallpaper-downloader-rs/packaging/arch
makepkg -si
```

The first build takes a while, because it downloads prebuilt graphics libraries and compiles everything else.

### Linux (other distributions)

Unpack the archive and run `./wallpaper-downloader-rs`. To have it show up in your application menu with its icon, copy three files into your home folder:

```sh
install -Dm755 wallpaper-downloader-rs ~/.local/bin/wallpaper-downloader-rs
install -Dm644 wallpaper-downloader-rs.desktop ~/.local/share/applications/wallpaper-downloader-rs.desktop
install -Dm644 wallpaper-downloader-rs.png ~/.local/share/icons/hicolor/128x128/apps/wallpaper-downloader-rs.png
```

(`~/.local/bin` needs to be on your `PATH` for the menu entry to find the program.)

You also need a working graphics driver (Mesa or your GPU vendor's) and the fontconfig library, which almost every desktop has already. The download is built on Ubuntu 24.04, so it needs a distribution at least that recent (glibc 2.39 or newer); on an older one, build it from source.

The tray icon needs a desktop that shows "status notifier" icons. KDE Plasma does out of the box. GNOME needs the *AppIndicator and KStatusNotifierItem Support* extension. If the app can't find a tray it shows its window anyway and turns off "Start minimized" so you aren't left without a way to reach it.

On Wayland the window's position can't be restored between runs, because Wayland doesn't let programs place their own windows. Its size and the open tab are still remembered.

### Starting automatically

Turn on **Start minimized** in the General tab, and then:

* **Windows:** press Win+R, enter `shell:startup`, and put a shortcut to the program in the folder that opens.
* **macOS:** System Settings, General, Login Items, and add the program.
* **Linux:** copy `wallpaper-downloader-rs.desktop` into `~/.config/autostart/`.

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

## Building from Source

You need Rust 1.95 or newer (install it with [rustup](https://rustup.rs)) and an internet connection, because the first build downloads prebuilt graphics libraries and takes a while.

### Linux

Install a C compiler, CMake, the [mold](https://github.com/rui314/mold) linker (the project is set up to link with it on Linux, see `.cargo/config.toml`) and the development files for the graphics and windowing libraries. mold needs GCC 12 or newer, or Clang.

Debian and Ubuntu:

```sh
sudo apt-get install build-essential cmake mold pkg-config libfontconfig1-dev libgl1-mesa-dev \
  libwayland-dev libx11-dev libx11-xcb-dev libxcursor-dev libxkbcommon-x11-dev libxrandr-dev \
  wayland-protocols
```

Fedora:

```sh
sudo dnf install gcc cmake mold pkgconf-pkg-config fontconfig-devel mesa-libGL-devel wayland-devel \
  wayland-protocols-devel libX11-devel libXcursor-devel libxkbcommon-x11-devel libXrandr-devel
```

Arch:

```sh
sudo pacman -S --needed base-devel cmake mold fontconfig mesa wayland wayland-protocols libx11 \
  libxcursor libxkbcommon-x11 libxrandr
```

The Debian and Ubuntu list is the one the automatic builds use. The Fedora and Arch package names are written from memory and haven't been tried, so if one is wrong please open an issue.

### macOS

Install the command line tools with `xcode-select --install`.

### Windows

Install the [Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/) with the **Desktop development with C++** workload, and use the MSVC version of Rust (`rustup default stable-x86_64-pc-windows-msvc`).

### Build and run

```sh
git clone https://github.com/Dragonrun1/wallpaper-downloader-rs.git
cd wallpaper-downloader-rs
cargo build --release
```

The program is `target/release/wallpaper-downloader-rs` (with `.exe` on Windows). The translations in `lang/` are compiled into it, so it needs no other files. If the build stops in `aws-lc-sys`, install CMake (and on Windows also NASM) and try again.

Before sending a change, run what the automatic checks run:

```sh
cargo fmt --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
```

### Without mold, or with an older compiler

Setting `RUSTFLAGS` replaces the project's linker setting, so either of these works on Linux:

```sh
# Link with the system's normal linker instead
RUSTFLAGS="" cargo build --release

# A GCC older than 12 can't use mold by itself, but Clang can
RUSTFLAGS="-C linker=clang -C link-arg=-fuse-ld=mold" cargo build --release
```

Use the same variable with `cargo run`, `cargo test` and `cargo clippy`.

## Making a Release

1. Change `version` in `Cargo.toml` and `pkgver` in `packaging/arch/PKGBUILD`, commit them, and push.
2. Tag that commit as `v` plus the version, for example `v0.2.0`, and push the tag.

The Release workflow then runs the checks, builds the app for every platform, and publishes a GitHub release with the archives, the `.deb` and `.rpm` packages, and `SHA256SUMS`. Once the tag is on GitHub, run `updpkgsums` in `packaging/arch/` and commit the new checksum. A tag with a suffix, such as `v0.2.0-rc1`, is published as a pre-release. The workflow stops if the tag doesn't match the version in `Cargo.toml`. To try the builds without publishing anything, use **Run workflow** on the Release page.
