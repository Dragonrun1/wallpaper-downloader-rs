//! The Changer's settings, as saved in the config file.

use crate::IntervalUnit;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ChangerConfig {
    pub enabled: bool,
    pub interval: u32,
    pub interval_unit: IntervalUnit,
    pub order: ChangeOrder,
    pub monitor_mode: MonitorMode,
    pub restore_on_start: bool,
}

impl Default for ChangerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            interval: 30,
            interval_unit: IntervalUnit::Minutes,
            order: ChangeOrder::Random,
            monitor_mode: MonitorMode::DifferentPerMonitor,
            restore_on_start: true,
        }
    }
}

impl ChangerConfig {
    pub fn interval_duration(&self) -> Duration {
        let n = u64::from(self.interval.max(1));
        let secs = match self.interval_unit {
            IntervalUnit::Seconds => n,
            IntervalUnit::Minutes => n * 60,
            IntervalUnit::Hours => n * 3600,
        };
        Duration::from_secs(secs)
    }
}

// Defined in the UI files, so the drop-downs and the saved settings share one list.
pub use crate::{ChangeOrder, MonitorMode};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_interval_is_a_duration() {
        let mut cfg = ChangerConfig { interval: 3, ..ChangerConfig::default() };
        for (unit, secs) in [(IntervalUnit::Seconds, 3), (IntervalUnit::Minutes, 180), (IntervalUnit::Hours, 10_800)] {
            cfg.interval_unit = unit;
            assert_eq!(cfg.interval_duration(), Duration::from_secs(secs));
        }
        cfg.interval = 0; // never zero: that would be a busy loop
        assert_eq!(cfg.interval_duration(), Duration::from_secs(10_800 / 3));
    }

    #[test]
    fn a_legacy_directories_key_is_ignored() {
        // Older config files kept the changer's folders here; they now live
        // in the Directories tab's settings.
        let cfg: ChangerConfig = toml::from_str("interval = 5\ndirectories = [\"/old\"]\n").unwrap();
        assert_eq!(cfg.interval, 5);
    }

    #[test]
    fn the_config_file_format_is_unchanged() {
        let cfg = ChangerConfig {
            enabled: true,
            interval: 5,
            interval_unit: IntervalUnit::Hours,
            order: ChangeOrder::OldestToNewest,
            monitor_mode: MonitorMode::SameOnAll,
            restore_on_start: false,
        };
        let text = toml::to_string_pretty(&cfg).unwrap();
        assert!(text.contains("interval_unit = \"hours\""), "{text}");
        assert!(text.contains("order = \"oldest_to_newest\""), "{text}");
        assert!(text.contains("monitor_mode = \"same_on_all\""), "{text}");
        let back: ChangerConfig = toml::from_str(&text).unwrap();
        assert_eq!(format!("{back:?}"), format!("{cfg:?}"));
    }
}
