use std::{collections::BTreeMap, io};

use serde::{Deserialize, Serialize};
use toml::Value;

use crate::state_file;

/// Where this lives in `state.toml`.
const SECTION: &str = "changer";

/// What the app last applied. Runtime state, not user settings.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// Last image used, so sequential order continues across restarts.
    pub last: Option<String>,
    /// Screen name -> wallpaper path.
    pub screens: BTreeMap<String, String>,
}

impl State {
    /// Never fails: missing or unreadable state just means a fresh start.
    pub fn load() -> Self {
        let file = state_file::load_table();
        if file.contains_key(SECTION) {
            state_file::section_of(&file, SECTION)
        } else {
            // The file as it was before it had tables: these keys were at the top.
            Value::Table(file).try_into().unwrap_or_default()
        }
    }

    pub fn save(&self) -> io::Result<()> {
        state_file::update(
            |file| {
                // Move on from the old layout.
                file.remove("last");
                file.remove("screens");
            },
            SECTION,
            self,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_file_from_before_it_had_tables_still_loads() {
        let old: toml::Table = "last = \"/pics/a.jpg\"\n[screens]\nDP-1 = \"/pics/a.jpg\"\n"
            .parse()
            .unwrap();
        let state: State = Value::Table(old).try_into().unwrap();
        assert_eq!(state.last.as_deref(), Some("/pics/a.jpg"));
        assert_eq!(
            state.screens.get("DP-1").map(String::as_str),
            Some("/pics/a.jpg")
        );
    }
}
