// src/config/mod.rs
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

mod changer_config;
mod directories_config;
mod general_config;
mod migrate;
mod providers_config;

pub use changer_config::{ChangeOrder, ChangerConfig, MonitorMode};
pub use directories_config::{DirectoriesConfig, default_wallpaper_dir};
pub use general_config::GeneralConfig;
use migrate::Upgrade;
pub use providers_config::ProvidersConfig;
use serde::{Deserialize, Serialize};
use std::{fs, io};

use crate::files::{self, AppFile};

const FILE: AppFile = AppFile::config("config.toml");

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
    /// Whether a config file has been saved yet. If not, this is the first
    /// run (or the settings were deleted).
    pub fn file_exists() -> bool {
        FILE.path().is_some_and(|path| path.exists())
    }

    /// Never fails: a missing file gives defaults, and an unreadable or
    /// corrupt file is moved aside to `config.toml.bak` and replaced by defaults.
    /// A file from an older version is upgraded (a copy of the original is kept
    /// as `config.toml.v<N>.bak`); one from a newer version is read as far as
    /// possible and likewise copied before it can be overwritten.
    pub fn load() -> Self {
        let Some(path) = FILE.path() else {
            return Self::default();
        };
        match files::read_text(&path) {
            Ok(Some(text)) => match Self::parse(&text) {
                Ok((cfg, how)) => {
                    if let Upgrade::Migrated { from: v } | Upgrade::Newer { found: v } = how {
                        eprintln!(
                            "Config {} is version {v}; this is version {}",
                            path.display(),
                            migrate::CURRENT
                        );
                        let _ = fs::copy(&path, files::appended(&path, &format!("v{v}.bak")));
                    }
                    cfg
                }
                Err(e) => {
                    eprintln!("Config {} is invalid ({e}); using defaults", path.display());
                    let _ = fs::rename(&path, files::appended(&path, "bak"));
                    Self::default()
                }
            },
            Ok(None) => {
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
        let mut cfg: Self = toml::Value::Table(table)
            .try_into()
            .map_err(|e| e.to_string())?;
        cfg.version = migrate::CURRENT;
        Ok((cfg, how))
    }

    /// Crash-safe: a half-written file is never left in place of the config.
    pub fn save(&self) -> io::Result<()> {
        FILE.save_toml(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Interval, IntervalUnit};

    #[test]
    fn a_saved_config_starts_with_its_version() {
        let text = toml::to_string_pretty(&Config::default()).unwrap();
        assert!(
            text.starts_with(&format!("version = {}\n", migrate::CURRENT)),
            "{text}"
        );
    }

    #[test]
    fn a_file_from_before_versioning_still_loads() {
        let old = "[changer]\nenabled = true\ninterval = 5\ninterval_unit = \"hours\"\ndirectories = [\"/old\"]\n";
        let (cfg, how) = Config::parse(old).unwrap();
        assert!(cfg.changer.enabled);
        assert_eq!(
            cfg.changer.interval,
            Interval {
                every: 5,
                unit: IntervalUnit::Hours
            }
        );
        assert_eq!(cfg.version, migrate::CURRENT);
        assert_eq!(how, Upgrade::Migrated { from: 1 });
    }

    #[test]
    fn an_upgraded_config_saves_in_the_new_format_and_loads_as_current() {
        let (cfg, _) =
            Config::parse("[changer]\ninterval = 2\ninterval_unit = \"hours\"\n").unwrap();
        let text = toml::to_string_pretty(&cfg).unwrap();
        assert!(
            text.starts_with(&format!("version = {}\n", migrate::CURRENT)),
            "{text}"
        );
        assert!(!text.contains("interval_unit"), "{text}");
        let (again, how) = Config::parse(&text).unwrap();
        assert_eq!(how, Upgrade::Current);
        assert_eq!(format!("{again:?}"), format!("{cfg:?}"));
    }

    #[test]
    fn a_newer_file_is_read_as_far_as_possible_and_flagged() {
        let (cfg, how) =
            Config::parse("version = 99\n[changer]\nenabled = true\nbrand_new = 1\n").unwrap();
        assert!(cfg.changer.enabled);
        assert_eq!(
            cfg.version,
            migrate::CURRENT,
            "saving must not claim the newer version"
        );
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
