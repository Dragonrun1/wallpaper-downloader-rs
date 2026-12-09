// src/config/general_config.rs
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

use crate::Translations;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub language: Translations,
    /// Start with only the tray icon showing, not the window.
    pub start_minimized: bool,
    pub show_tray_icon: bool,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            language: Translations::default(),
            start_minimized: false,
            show_tray_icon: true,
        }
    }
}

impl GeneralConfig {
    /// Whether to leave the window hidden at startup. Without a tray icon
    /// there would be no way to open it, so that setting wins.
    pub fn start_hidden(&self) -> bool {
        self.start_minimized && self.show_tray_icon
    }
}
impl Translations {
    /// The folder under `lang/` that holds this language's translation, which
    /// is the name `slint::select_bundled_translation` wants. English is the
    /// language the UI is written in, so it needs no file.
    pub fn locale(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::De => "de",
            Self::Es => "es",
            Self::Ja => "ja",
            Self::ZhHans => "zh-Hans",
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    const ALL: [Translations; 5] = [
        Translations::En,
        Translations::De,
        Translations::Es,
        Translations::Ja,
        Translations::ZhHans,
    ];

    #[test]
    fn every_language_but_english_has_a_translation_file() {
        for language in ALL {
            if language == Translations::En {
                continue;
            }
            let po = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("lang")
                .join(language.locale().to_lowercase())
                .join("LC_MESSAGES")
                .join(format!("{}.po", env!("CARGO_PKG_NAME")));
            assert!(po.exists(), "missing {}", po.display());
        }
    }

    #[test]
    fn the_language_is_saved_by_name() {
        let text = toml::to_string(&GeneralConfig {
            language: Translations::Es,
            ..Default::default()
        })
        .unwrap();
        assert!(text.contains("language = \"es\"\n"), "{text}");
    }

    #[test]
    fn every_language_has_its_own_saved_name_and_folder_name() {
        let saved = ["en", "de", "es", "ja", "zh_hans"];
        for (language, name) in ALL.into_iter().zip(saved) {
            let text = toml::to_string(&GeneralConfig {
                language,
                ..Default::default()
            })
            .unwrap();
            assert!(text.contains(&format!("language = \"{name}\"\n")), "{text}");
            let back: GeneralConfig = toml::from_str(&text).unwrap();
            assert_eq!(back.language, language);
        }
        let mut folders: Vec<_> = ALL.iter().map(|l| l.locale()).collect();
        folders.sort_unstable();
        folders.dedup();
        assert_eq!(folders.len(), ALL.len(), "two languages share a folder");
    }

    #[test]
    fn a_file_from_before_the_tray_settings_still_loads() {
        let cfg: GeneralConfig = toml::from_str("language = \"es\"\n").unwrap();
        assert!(cfg.show_tray_icon);
        assert!(!cfg.start_minimized);
    }

    #[test]
    fn a_hidden_start_needs_the_tray_icon() {
        let cfg = |start_minimized, show_tray_icon| GeneralConfig {
            start_minimized,
            show_tray_icon,
            ..Default::default()
        };
        assert!(cfg(true, true).start_hidden());
        assert!(
            !cfg(true, false).start_hidden(),
            "the window would be unreachable"
        );
        assert!(!cfg(false, true).start_hidden());
        assert!(!cfg(false, false).start_hidden());
    }
}
