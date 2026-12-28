// src/state_file.rs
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

//! `state.toml`: what the app remembers between runs, as opposed to what the
//! person chose (that is `config.toml`).
//!
//! Different parts keep their memory in the same file, each in a table of its
//! own: `[changer]` for what was last applied, `[view]` for the window and the
//! gallery. Saving one part changes only its table, so they never overwrite
//! each other.

use std::io;

use serde::{Serialize, de::DeserializeOwned};
use toml::{Table, Value};

use crate::files::AppFile;

const FILE: AppFile = AppFile::data("state.toml");

/// The whole file. Empty if it is missing or invalid.
pub fn load_table() -> Table {
    FILE.load_toml_or_default()
}

/// One part's memory: its table in the file, or the defaults if it has none,
/// or it is damaged.
pub fn load<T: DeserializeOwned + Default>(section: &str) -> T {
    section_of(&load_table(), section)
}

pub fn section_of<T: DeserializeOwned + Default>(file: &Table, section: &str) -> T {
    match file.get(section) {
        None => T::default(),
        Some(value) => value.clone().try_into().unwrap_or_else(|e| {
            eprintln!("Ignoring damaged [{section}] in state.toml: {e}");
            T::default()
        }),
    }
}

/// Write one part's memory, leaving the other parts' as they are.
pub fn save<T: Serialize>(section: &str, value: &T) -> io::Result<()> {
    update(|_| {}, section, value)
}

/// Like `save`, with a chance to clean up other keys in the same write.
pub fn update<T: Serialize>(
    tidy: impl FnOnce(&mut Table),
    section: &str,
    value: &T,
) -> io::Result<()> {
    let value = Value::try_from(value).map_err(io::Error::other)?;
    FILE.update_toml(|file| {
        tidy(file);
        file.insert(section.to_owned(), value);
    })
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    #[serde(default)]
    struct Part {
        n: u32,
    }

    fn table(text: &str) -> Table {
        text.parse().unwrap()
    }

    #[test]
    fn each_part_reads_its_own_table() {
        let file = table("[a]\nn = 1\n[b]\nn = 2\n");
        assert_eq!(section_of::<Part>(&file, "a"), Part { n: 1 });
        assert_eq!(section_of::<Part>(&file, "b"), Part { n: 2 });
    }

    #[test]
    fn a_missing_or_damaged_table_gives_the_defaults() {
        let file = table("[a]\nn = \"many\"\n");
        assert_eq!(section_of::<Part>(&file, "a"), Part::default());
        assert_eq!(section_of::<Part>(&file, "nope"), Part::default());
    }
}
