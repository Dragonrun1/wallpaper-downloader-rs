// src/directories/mod.rs
use std::path::{Path, PathBuf};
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
    let downloads = cfg.download_dir.trim();
    let uses_downloads = !downloads.is_empty()
        && (effective_primary_changer_dir(cfg).is_some_and(|p| p.as_path() == Path::new(downloads))
        || cfg.extra_changer_dirs.iter().any(|d| d.trim() == downloads));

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
    // Favorites live in their own folder now, but anyone who changes
    // wallpapers from the downloads should still get them.
    if uses_downloads {
        if let Some(favorites) = active_favorites_dir(cfg) {
            push_unique(&favorites.to_string_lossy());
        }
    }
    dirs
}

/// Every folder that can hold the library's images, favorites first: the
/// favorites folder if one is set (even while it is switched off, so pictures
/// left there stay visible) and the download folder.
pub fn image_dirs(cfg: &DirectoriesConfig) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let favorites = cfg.favorites_dir.trim();
    if !favorites.is_empty() {
        dirs.push(PathBuf::from(favorites));
    }
    let downloads = cfg.download_dir.trim();
    if !downloads.is_empty() {
        let path = PathBuf::from(downloads);
        if !dirs.contains(&path) {
            dirs.push(path);
        }
    }
    dirs
}

/// Returns the favorites directory only when separate favorites storage is
/// enabled and a nonempty path is configured.
pub fn active_favorites_dir(cfg: &DirectoriesConfig) -> Option<PathBuf> {
    if !cfg.separate_favorites_dir {
        return None;
    }
    let trimmed = cfg.favorites_dir.trim();
    (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> DirectoriesConfig {
        DirectoriesConfig {
            download_dir: "/pics/downloads".into(),
            is_download_primary: true,
            changer_dir: String::new(),
            extra_changer_dirs: Vec::new(),
            separate_favorites_dir: true,
            favorites_dir: "/pics/favorites".into(),
            ..DirectoriesConfig::default()
        }
    }

    #[test]
    fn the_favorites_folder_is_only_active_when_switched_on_and_set() {
        assert_eq!(active_favorites_dir(&cfg()), Some(PathBuf::from("/pics/favorites")));
        assert_eq!(active_favorites_dir(&DirectoriesConfig { separate_favorites_dir: false, ..cfg() }), None);
        assert_eq!(active_favorites_dir(&DirectoriesConfig { favorites_dir: "  ".into(), ..cfg() }), None);
    }

    #[test]
    fn the_image_folders_list_favorites_first_even_when_switched_off() {
        assert_eq!(image_dirs(&cfg()), vec![PathBuf::from("/pics/favorites"), PathBuf::from("/pics/downloads")]);
        let off = DirectoriesConfig { separate_favorites_dir: false, ..cfg() };
        assert_eq!(image_dirs(&off).len(), 2, "files left in the favorites folder must stay visible");
        let none = DirectoriesConfig { favorites_dir: String::new(), ..cfg() };
        assert_eq!(image_dirs(&none), vec![PathBuf::from("/pics/downloads")]);
        let same = DirectoriesConfig { favorites_dir: "/pics/downloads".into(), ..cfg() };
        assert_eq!(image_dirs(&same).len(), 1);
    }

    #[test]
    fn the_changer_keeps_using_favorites_when_it_uses_the_downloads() {
        assert_eq!(
            all_changer_dirs(&cfg()),
            vec![PathBuf::from("/pics/downloads"), PathBuf::from("/pics/favorites")]
        );
    }

    #[test]
    fn the_changer_does_not_get_favorites_when_it_uses_other_folders() {
        let own = DirectoriesConfig { is_download_primary: false, changer_dir: "/pics/mine".into(), ..cfg() };
        assert_eq!(all_changer_dirs(&own), vec![PathBuf::from("/pics/mine")]);

        let off = DirectoriesConfig { separate_favorites_dir: false, ..cfg() };
        assert_eq!(all_changer_dirs(&off), vec![PathBuf::from("/pics/downloads")]);
    }
}
