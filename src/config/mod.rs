mod changer_config;
mod directories_config;
mod general_config;
mod migrate;
mod providers_config;

pub use changer_config::{ChangeOrder, ChangerConfig, MonitorMode};
use directories::ProjectDirs;
use migrate::Upgrade;
pub use directories_config::{DirectoriesConfig, default_wallpaper_dir};
pub use general_config::GeneralConfig;
pub use providers_config::ProvidersConfig;
use serde::{Deserialize, Serialize};
use std::{fs, io, path::PathBuf};

/// Everything saved in `config.toml`.
///
/// `version` is the file format (see `migrate`). It is always the current
/// one in memory: older files are upgraded as they are read.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub version: u32,
    pub changer: ChangerConfig,
    pub directories: DirectoriesConfig,
    pub general: GeneralConfig,
    pub providers: ProvidersConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: migrate::CURRENT,
            changer: ChangerConfig::default(),
            directories: DirectoriesConfig::default(),
            general: GeneralConfig::default(),
            providers: ProvidersConfig::default(),
        }
    }
}

impl Config {
    pub fn path() -> Option<PathBuf> {
        ProjectDirs::from("", "", "wallpaper-downloader-rs")
            .map(|d| d.config_dir().join("config.toml"))
    }

    /// Never fails: a missing file gives defaults, and an unreadable or
    /// corrupt file is moved aside to `config.toml.bak` and replaced by defaults.
    /// A file from an older version is upgraded (a copy of the original is kept
    /// as `config.toml.v<N>.bak`); one from a newer version is read as far as
    /// possible and likewise copied before it can be overwritten.
    pub fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        match fs::read_to_string(&path) {
            Ok(text) => match Self::parse(&text) {
                Ok((cfg, how)) => {
                    if let Upgrade::Migrated { from: v } | Upgrade::Newer { found: v } = how {
                        eprintln!("Config {} is version {v}; this is version {}", path.display(), migrate::CURRENT);
                        let _ = fs::copy(&path, path.with_extension(format!("toml.v{v}.bak")));
                    }
                    cfg
                }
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
            }
            Err(e) => {
                eprintln!("Could not read config {}: {e}", path.display());
                Self::default()
            }
        }
    }

    /// Reads a config file's text, upgrading it first if it is from an older version.
    fn parse(text: &str) -> Result<(Self, Upgrade), String> {
        let mut table: toml::Table = toml::from_str(text).map_err(|e| e.to_string())?;
        let how = migrate::upgrade(&mut table)?;
        let mut cfg: Self = toml::Value::Table(table).try_into().map_err(|e| e.to_string())?;
        cfg.version = migrate::CURRENT;
        Ok((cfg, how))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Interval, IntervalUnit};

    #[test]
    fn a_saved_config_starts_with_its_version() {
        let text = toml::to_string_pretty(&Config::default()).unwrap();
        assert!(text.starts_with(&format!("version = {}\n", migrate::CURRENT)), "{text}");
    }

    #[test]
    fn a_file_from_before_versioning_still_loads() {
        let old = "[changer]\nenabled = true\ninterval = 5\ninterval_unit = \"hours\"\ndirectories = [\"/old\"]\n";
        let (cfg, how) = Config::parse(old).unwrap();
        assert!(cfg.changer.enabled);
        assert_eq!(cfg.changer.interval, Interval { every: 5, unit: IntervalUnit::Hours });
        assert_eq!(cfg.version, migrate::CURRENT);
        assert_eq!(how, Upgrade::Migrated { from: 1 });
    }

    #[test]
    fn an_upgraded_config_saves_in_the_new_format_and_loads_as_current() {
        let (cfg, _) = Config::parse("[changer]\ninterval = 2\ninterval_unit = \"hours\"\n").unwrap();
        let text = toml::to_string_pretty(&cfg).unwrap();
        assert!(text.starts_with(&format!("version = {}\n", migrate::CURRENT)), "{text}");
        assert!(!text.contains("interval_unit"), "{text}");
        let (again, how) = Config::parse(&text).unwrap();
        assert_eq!(how, Upgrade::Current);
        assert_eq!(format!("{again:?}"), format!("{cfg:?}"));
    }

    #[test]
    fn a_newer_file_is_read_as_far_as_possible_and_flagged() {
        let (cfg, how) = Config::parse("version = 99\n[changer]\nenabled = true\nbrand_new = 1\n").unwrap();
        assert!(cfg.changer.enabled);
        assert_eq!(cfg.version, migrate::CURRENT, "saving must not claim the newer version");
        assert_eq!(how, Upgrade::Newer { found: 99 });
    }

    #[test]
    fn broken_files_are_errors() {
        assert!(Config::parse("this is not toml").is_err());
        assert!(Config::parse("version = \"one\"").is_err());
        assert!(Config::parse("[changer]\nenabled = \"yes\"").is_err());
        // Wrong data is carried over as it is, not quietly replaced.
        assert!(Config::parse("[changer]\ninterval = \"soon\"").is_err());
    }
}
