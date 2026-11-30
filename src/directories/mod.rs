// src/directories/mod.rs
use std::path::PathBuf;
use crate::config::DirectoriesConfig;

/// Resolves the active primary changer directory, falling back to the
/// download directory when `is_download_primary` is enabled.
pub fn effective_primary_changer_dir(cfg: &DirectoriesConfig) -> Option<PathBuf> {
    let raw = if cfg.is_download_primary {
        cfg.download_dir.trim()
    } else {
        cfg.changer_dir.trim()
    };
    (!raw.is_empty()).then(|| PathBuf::from(raw))
}

/// Returns the primary changer directory followed by any nonempty extra
/// changer directories (deduplicated while preserving order).
pub fn all_changer_dirs(cfg: &DirectoriesConfig) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let mut push_unique = |candidate: &str| {
        let trimmed = candidate.trim();
        if trimmed.is_empty() {
            return;
        }
        let path = PathBuf::from(trimmed);
        if !dirs.contains(&path) {
            dirs.push(path);
        }
    };

    if let Some(primary) = effective_primary_changer_dir(cfg) {
        push_unique(&primary.to_string_lossy());
    }
    for extra in &cfg.extra_changer_dirs {
        push_unique(extra);
    }
    dirs
}

/// Returns the favorites directory only when separate favorites storage is
/// enabled and a nonempty path is configured.
// The settings for this are on the Directories tab, but marking a favorite
// doesn't use the folder yet. When it does, this lint expectation will fail
// and can simply be deleted.
#[expect(dead_code, reason = "separate favorites folder is not implemented yet")]
pub fn active_favorites_dir(cfg: &DirectoriesConfig) -> Option<PathBuf> {
    if !cfg.separate_favorites_dir {
        return None;
    }
    let trimmed = cfg.favorites_dir.trim();
    (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
}
