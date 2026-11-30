use crate::Translations;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub language: Translations,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            language: Translations::default(),
        }
    }
}
impl Translations {
    /// The folder under `lang/` that holds this language's translation, which
    /// is the name `slint::select_bundled_translation` wants. English is the
    /// language the UI is written in, so it needs no file.
    pub fn locale(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Es => "es",
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn every_language_but_english_has_a_translation_file() {
        for language in [Translations::En, Translations::Es] {
            if language == Translations::En {
                continue;
            }
            let po = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("lang")
                .join(language.locale())
                .join("LC_MESSAGES")
                .join(format!("{}.po", env!("CARGO_PKG_NAME")));
            assert!(po.exists(), "missing {}", po.display());
        }
    }

    #[test]
    fn the_language_is_saved_by_name() {
        let text = toml::to_string(&GeneralConfig { language: Translations::Es }).unwrap();
        assert_eq!(text, "language = \"es\"\n");
    }
}
