// config.rs
use std::{fs, io, path::PathBuf};
use directories::{ProjectDirs, UserDirs};
use serde::{Deserialize, Serialize};
use crate::changer::ChangerConfig;
use crate::providers::ProvidersConfig;

/// `<Pictures>/wallpapers`, using the platform's own Pictures folder
/// (XDG on Linux, including localized names, plus Windows and macOS).
pub fn default_wallpaper_dir() -> Option<PathBuf> {
    UserDirs::new()?.picture_dir().map(|p| p.join("wallpapers"))
}

fn default_download_dir() -> String {
    default_wallpaper_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DirectoriesConfig {
    pub download_dir: String,
    pub max_size_mb: u64,
    pub is_download_primary: bool,
    pub changer_dir: String,
    pub extra_changer_dirs: Vec<String>,
    pub separate_favorites_dir: bool,
    pub favorites_dir: String,
}

impl Default for DirectoriesConfig {
    fn default() -> Self {
        Self {
            download_dir: default_download_dir(),
            max_size_mb: 256,
            is_download_primary: true,
            changer_dir: String::new(),
            extra_changer_dirs: Vec::new(),
            separate_favorites_dir: false,
            favorites_dir: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub changer: ChangerConfig,
    pub directories: DirectoriesConfig,
    pub providers: ProvidersConfig,
}

impl Config {
    pub fn path() -> Option<PathBuf> {
        ProjectDirs::from("", "", "wallpaper-downloader-rs")
            .map(|d| d.config_dir().join("config.toml"))
    }

    /// Never fails: a missing file gives defaults, and an unreadable or
    /// corrupt file is moved aside to `config.toml.bak` and replaced by defaults.
    pub fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        match fs::read_to_string(&path) {
            Ok(text) => match toml::from_str(&text) {
                Ok(cfg) => cfg,
                Err(e) => {
                    eprintln!("Config {} is invalid ({e}); using defaults", path.display());
                    let _ = fs::rename(&path, path.with_extension("toml.bak"));
                    Self::default()
                }
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if let Some(dir) = default_wallpaper_dir() {
                    let _ = fs::create_dir_all(dir);
                }
                Self::default()
            },
            Err(e) => {
                eprintln!("Could not read config {}: {e}", path.display());
                Self::default()
            }
        }
    }

    /// Writes to a temp file first, then renames, so a crash mid-write
    /// can't leave a half-written configuration file.
    pub fn save(&self) -> io::Result<()> {
        let path = Self::path()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no config directory"))?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = toml::to_string_pretty(self).map_err(io::Error::other)?;
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, text)?;
        fs::rename(&tmp, &path)
    }
}
