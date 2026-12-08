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
    /// Wallhaven is on and the others are off. Every provider gets an entry,
    /// so a new one shows up in `config.toml` without any change here.
    fn default() -> Self {
        let settings = ProviderId::ALL
            .into_iter()
            .map(|id| {
                let settings = ProviderSettings {
                    enabled: id == ProviderId::Wallhaven,
                    ..Default::default()
                };
                (id.key().to_owned(), settings)
            })
            .collect();
        Self {
            schedule: ScheduleConfig::default(),
            resolution: ResolutionFilter::default(),
            keywords: Vec::new(),
            forbidden_tags: Vec::new(),
            settings,
        }
    }
}

impl ProvidersConfig {
    /// The settings for `id`. A provider with no entry, such as one added
    /// after the config file was written, gets the defaults.
    pub fn settings_for(&self, id: ProviderId) -> ProviderSettings {
        self.settings.get(id.key()).cloned().unwrap_or_default()
    }

    /// The providers that are switched on, in the usual order.
    pub fn enabled(&self) -> Vec<ProviderId> {
        ProviderId::ALL
            .into_iter()
            .filter(|&id| self.settings_for(id).enabled)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_lists_every_provider_and_turns_on_only_wallhaven() {
        let cfg = ProvidersConfig::default();
        for id in ProviderId::ALL {
            assert!(
                cfg.settings.contains_key(id.key()),
                "{} has no entry",
                id.label()
            );
        }
        assert_eq!(cfg.enabled(), vec![ProviderId::Wallhaven]);
    }

    #[test]
    fn a_provider_missing_from_the_file_gets_the_default_settings() {
        let cfg: ProvidersConfig = toml::from_str("[settings.bing]\nenabled = true\n").unwrap();
        assert!(cfg.settings_for(ProviderId::Bing).enabled);
        assert_eq!(
            cfg.settings_for(ProviderId::DeviantArt),
            ProviderSettings::default()
        );
        assert_eq!(cfg.enabled(), vec![ProviderId::Bing]);
    }
}
