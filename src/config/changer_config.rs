// src/config/changer_config.rs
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

//! The Changer's settings, as saved in the config file.

use crate::{Interval, IntervalUnit};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ChangerConfig {
    pub enabled: bool,
    pub interval: Interval,
    pub order: ChangeOrder,
    pub monitor_mode: MonitorMode,
    pub restore_on_start: bool,
}

impl Default for ChangerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            interval: Interval {
                every: 30,
                unit: IntervalUnit::Minutes,
            },
            order: ChangeOrder::Random,
            monitor_mode: MonitorMode::DifferentPerMonitor,
            restore_on_start: true,
        }
    }
}

// Defined in the UI files, so the drop-downs and the saved settings share one list.
pub use crate::{ChangeOrder, MonitorMode};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_legacy_directories_key_is_ignored() {
        // Older config files kept the changer's folders here; they now live
        // in the Directories tab's settings.
        let cfg: ChangerConfig = toml::from_str(
            "interval = { every = 5, unit = \"hours\" }\ndirectories = [\"/old\"]\n",
        )
        .unwrap();
        assert_eq!(
            cfg.interval,
            Interval {
                every: 5,
                unit: IntervalUnit::Hours
            }
        );
    }

    #[test]
    fn the_config_file_format() {
        let cfg = ChangerConfig {
            enabled: true,
            interval: Interval {
                every: 5,
                unit: IntervalUnit::Hours,
            },
            order: ChangeOrder::OldestToNewest,
            monitor_mode: MonitorMode::SameOnAll,
            restore_on_start: false,
        };
        let text = toml::to_string_pretty(&cfg).unwrap();
        assert!(text.contains("every = 5"), "{text}");
        assert!(text.contains("unit = \"hours\""), "{text}");
        assert!(text.contains("order = \"oldest_to_newest\""), "{text}");
        assert!(text.contains("monitor_mode = \"same_on_all\""), "{text}");
        let back: ChangerConfig = toml::from_str(&text).unwrap();
        assert_eq!(format!("{back:?}"), format!("{cfg:?}"));
    }
}
