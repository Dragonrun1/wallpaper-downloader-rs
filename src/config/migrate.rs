// src/config/migrate.rs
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

//! Upgrading config files written by older versions of the app.
//!
//! Files without a `version` key predate versioning and count as version 1.
//! To change the file format in a way old files can't be read as-is, add one
//! step to `STEPS`: a function that rewrites the raw TOML of version N into
//! version N + 1. The current version follows from the number of steps, and
//! `load` runs whichever steps a file still needs before it is read into
//! `Config`. Steps never need to look at the types, so old formats can be
//! reshaped (or dropped) without keeping the old structs around.

use toml::{Table, Value};

/// Rewrites a table from one version to the next.
type Step = fn(&mut Table);

/// `STEPS[0]` upgrades version 1 to 2, `STEPS[1]` version 2 to 3, and so on.
const STEPS: &[Step] = &[v1_to_v2];

/// The version this build reads and writes.
pub const CURRENT: u32 = STEPS.len() as u32 + 1;

/// 1 → 2: the changer's `interval` and `interval_unit` become one `interval`
/// table (`every`, `unit`), shared with the providers' schedule, and the
/// unused `changer.directories` is dropped.
fn v1_to_v2(root: &mut Table) {
    let Some(Value::Table(changer)) = root.get_mut("changer") else {
        return;
    };
    changer.remove("directories");

    if matches!(changer.get("interval"), Some(Value::Table(_))) {
        changer.remove("interval_unit"); // already nested, e.g. edited by hand
        return;
    }
    let every = changer.remove("interval");
    let unit = changer.remove("interval_unit");
    if every.is_none() && unit.is_none() {
        return; // nothing was saved, so the defaults apply
    }
    // The version 1 defaults are written out on purpose: a step describes the
    // old format, so it must not change when today's defaults do.
    let mut interval = Table::new();
    interval.insert("every".into(), every.unwrap_or(Value::Integer(30)));
    interval.insert(
        "unit".into(),
        unit.unwrap_or_else(|| Value::String("minutes".into())),
    );
    changer.insert("interval".into(), Value::Table(interval));
}

/// What `upgrade` found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Upgrade {
    /// Already the current version.
    Current,
    /// Was an older version and has been brought up to date.
    Migrated { from: u32 },
    /// Written by a newer version of the app; left as it was.
    Newer { found: u32 },
}

/// Bring `table` up to `CURRENT`. Fails if its `version` makes no sense.
pub fn upgrade(table: &mut Table) -> Result<Upgrade, String> {
    run(table, STEPS)
}

fn run(table: &mut Table, steps: &[Step]) -> Result<Upgrade, String> {
    let current = steps.len() as u32 + 1;
    let found = version_of(table)?;
    if found > current {
        return Ok(Upgrade::Newer { found });
    }
    for version in found..current {
        steps[version as usize - 1](table);
        table.insert("version".into(), Value::Integer(i64::from(version) + 1));
    }
    Ok(if found == current {
        Upgrade::Current
    } else {
        Upgrade::Migrated { from: found }
    })
}

fn version_of(table: &Table) -> Result<u32, String> {
    match table.get("version") {
        None => Ok(1),
        Some(Value::Integer(n)) => u32::try_from(*n)
            .ok()
            .filter(|&v| v >= 1)
            .ok_or_else(|| format!("version {n} is not a valid config version")),
        Some(other) => Err(format!(
            "version must be a whole number, not {}",
            other.type_str()
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(text: &str) -> Table {
        text.parse().unwrap()
    }

    fn rename_a_to_b(t: &mut Table) {
        if let Some(v) = t.remove("a") {
            t.insert("b".into(), v);
        }
    }

    fn add_c(t: &mut Table) {
        t.insert("c".into(), Value::Boolean(true));
    }

    #[test]
    fn a_file_without_a_version_is_version_one() {
        assert_eq!(version_of(&table("x = 1")), Ok(1));
        assert_eq!(version_of(&table("version = 3")), Ok(3));
    }

    #[test]
    fn nonsense_versions_are_rejected() {
        for bad in [
            "version = 0",
            "version = -2",
            "version = \"two\"",
            "version = 1.5",
        ] {
            assert!(version_of(&table(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn steps_run_in_order_from_the_files_version() {
        let steps: &[Step] = &[rename_a_to_b, add_c];

        let mut old = table("a = 1");
        assert_eq!(run(&mut old, steps), Ok(Upgrade::Migrated { from: 1 }));
        assert_eq!(old, table("b = 1\nc = true\nversion = 3"));

        let mut mid = table("version = 2\na = 1");
        assert_eq!(run(&mut mid, steps), Ok(Upgrade::Migrated { from: 2 }));
        assert_eq!(
            mid,
            table("a = 1\nc = true\nversion = 3"),
            "the first step must be skipped"
        );
    }

    #[test]
    fn a_current_file_is_left_alone() {
        let steps: &[Step] = &[rename_a_to_b];
        let mut t = table("version = 2\na = 1");
        assert_eq!(run(&mut t, steps), Ok(Upgrade::Current));
        assert_eq!(t, table("version = 2\na = 1"));
    }

    #[test]
    fn a_newer_file_is_left_alone() {
        let steps: &[Step] = &[rename_a_to_b];
        let mut t = table("version = 9\na = 1");
        assert_eq!(run(&mut t, steps), Ok(Upgrade::Newer { found: 9 }));
        assert_eq!(t, table("version = 9\na = 1"));
    }

    #[test]
    fn with_no_steps_an_unversioned_file_is_current() {
        let mut t = table("[changer]\nenabled = true");
        assert_eq!(run(&mut t, &[]), Ok(Upgrade::Current));
        assert_eq!(CURRENT, STEPS.len() as u32 + 1);
    }

    #[test]
    fn the_changer_interval_is_nested() {
        let mut t = table(
            "[changer]\nenabled = true\ninterval = 2\ninterval_unit = \"hours\"\norder = \"random\"\n\n[general]\nlanguage = \"en\"\n",
        );
        assert_eq!(upgrade(&mut t), Ok(Upgrade::Migrated { from: 1 }));
        assert_eq!(
            t,
            table(
                "version = 2\n[changer]\nenabled = true\norder = \"random\"\ninterval = { every = 2, unit = \"hours\" }\n\n[general]\nlanguage = \"en\"\n"
            )
        );
    }

    #[test]
    fn a_missing_half_gets_the_version_1_default() {
        let mut only_count = table("[changer]\ninterval = 5");
        upgrade(&mut only_count).unwrap();
        assert_eq!(
            only_count["changer"]["interval"],
            Value::Table(table("every = 5\nunit = \"minutes\""))
        );

        let mut only_unit = table("[changer]\ninterval_unit = \"seconds\"");
        upgrade(&mut only_unit).unwrap();
        assert_eq!(
            only_unit["changer"]["interval"],
            Value::Table(table("every = 30\nunit = \"seconds\""))
        );
    }

    #[test]
    fn nothing_saved_means_nothing_to_move() {
        let mut t = table("[changer]\nenabled = true");
        upgrade(&mut t).unwrap();
        assert_eq!(t, table("version = 2\n[changer]\nenabled = true"));

        let mut no_changer = table("[general]\nlanguage = \"en\"");
        upgrade(&mut no_changer).unwrap();
        assert_eq!(
            no_changer,
            table("version = 2\n[general]\nlanguage = \"en\"")
        );
    }

    #[test]
    fn an_already_nested_interval_is_kept() {
        let mut t = table(
            "[changer]\ninterval = { every = 4, unit = \"hours\" }\ninterval_unit = \"minutes\"",
        );
        upgrade(&mut t).unwrap();
        assert_eq!(
            t,
            table("version = 2\n[changer]\ninterval = { every = 4, unit = \"hours\" }")
        );
    }

    #[test]
    fn the_old_changer_directories_are_dropped() {
        let mut t = table("[changer]\ndirectories = [\"/old\"]\nenabled = true");
        upgrade(&mut t).unwrap();
        assert_eq!(t, table("version = 2\n[changer]\nenabled = true"));
    }
}
