use std::{collections::BTreeMap, io};

use serde::{Deserialize, Serialize};

use crate::files::AppFile;

const FILE: AppFile = AppFile::data("state.toml");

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
        FILE.load_toml_or_default()
    }

    pub fn save(&self) -> io::Result<()> {
        FILE.save_toml(self)
    }
}
