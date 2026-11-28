use crate::providers::schedule::ScheduleConfig;
use crate::providers::{ProviderId, ProviderSettings, ResolutionFilter};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ProvidersConfig {
    pub schedule: ScheduleConfig,
    pub resolution: ResolutionFilter,
    /// Shared by every provider that supports searching.
    /// One is picked at random for each run; empty means no keyword.
    pub keywords: Vec<String>,
    /// Images with a tag containing any of these (case-insensitive) are skipped.
    pub forbidden_tags: Vec<String>,
    /// Keyed by `ProviderId::key()`.
    pub settings: BTreeMap<String, ProviderSettings>,
}

impl Default for ProvidersConfig {
    fn default() -> Self {
        // TODO: add the other providers
        let mut settings = BTreeMap::new();
        settings.insert(
            ProviderId::Wallhaven.key().to_owned(),
            ProviderSettings {
                enabled: true,
                ..Default::default()
            },
        );
        settings.insert(
            ProviderId::Bing.key().to_owned(),
            ProviderSettings::default(), // Bing: market empty = system locale
        );
        Self {
            schedule: ScheduleConfig::default(),
            resolution: ResolutionFilter::default(),
            keywords: Vec::new(),
            forbidden_tags: Vec::new(),
            settings,
        }
    }
}

// TODO: Are these really needed or does `config.rs` have something that takes care of this?
impl ProvidersConfig {
    pub fn settings_for(&self, id: ProviderId) -> ProviderSettings {
        self.settings.get(id.key()).cloned().unwrap_or_default()
    }

    pub fn enabled(&self) -> Vec<ProviderId> {
        ProviderId::ALL
            .into_iter()
            .filter(|&id| self.settings_for(id).enabled)
            .collect()
    }
}