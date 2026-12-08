// src/interval.rs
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

//! How often something happens. `Interval` and `IntervalUnit` are defined in
//! `ui/components/interval.slint`, so the pickers, the config files and the
//! schedulers all share them; this adds what they can do.

use std::time::Duration;

use crate::{Interval, IntervalUnit};

/// The range the interval pickers allow.
const EVERY_MIN: i32 = 1;
const EVERY_MAX: i32 = 9999;

impl IntervalUnit {
    pub fn secs(self) -> u64 {
        match self {
            Self::Seconds => 1,
            Self::Minutes => 60,
            Self::Hours => 3600,
        }
    }
}

impl Interval {
    /// Never zero: that would be a busy loop.
    pub fn duration(&self) -> Duration {
        Duration::from_secs(self.every.max(EVERY_MIN) as u64 * self.unit.secs())
    }

    /// The same interval with the count inside what the pickers allow.
    pub fn clamped(&self) -> Self {
        Self {
            every: self.every.clamp(EVERY_MIN, EVERY_MAX),
            unit: self.unit,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_interval_is_a_duration() {
        let mut interval = Interval {
            every: 3,
            unit: IntervalUnit::Seconds,
        };
        for (unit, secs) in [
            (IntervalUnit::Seconds, 3),
            (IntervalUnit::Minutes, 180),
            (IntervalUnit::Hours, 10_800),
        ] {
            interval.unit = unit;
            assert_eq!(interval.duration(), Duration::from_secs(secs));
        }
        interval.every = 0;
        assert_eq!(interval.duration(), Duration::from_secs(3600));
    }

    #[test]
    fn the_count_is_kept_inside_the_pickers_range() {
        let wild = |every| {
            Interval {
                every,
                unit: IntervalUnit::Minutes,
            }
            .clamped()
            .every
        };
        assert_eq!(
            (wild(-5), wild(0), wild(30), wild(100_000)),
            (1, 1, 30, 9999)
        );
    }

    #[test]
    fn the_saved_form_is_a_count_and_a_unit() {
        let interval = Interval {
            every: 5,
            unit: IntervalUnit::Hours,
        };
        let text = toml::to_string(&interval).unwrap();
        assert_eq!(text, "every = 5\nunit = \"hours\"\n");
        assert_eq!(toml::from_str::<Interval>(&text).unwrap(), interval);
    }
}
