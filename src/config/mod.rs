mod changer_config;
mod directories_config;
mod general_config;
mod providers_config;

pub use changer_config::{ChangeOrder, ChangerConfig, MonitorMode};
use directories::ProjectDirs;
pub use directories_config::{DirectoriesConfig, default_wallpaper_dir};
pub use general_config::GeneralConfig;
pub use providers_config::ProvidersConfig;
use serde::{Deserialize, Serialize};
use std::{fs, io, path::PathBuf};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub changer: ChangerConfig,
    pub directories: DirectoriesConfig,
    pub general: GeneralConfig,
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
                if let Some(dir) = directories_config::default_wallpaper_dir() {
                    let _ = fs::create_dir_all(dir);
                }
                Self::default()
            }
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
