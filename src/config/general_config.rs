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