// src/directories/mod.rs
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

use crate::{config::DirectoriesConfig, files};
use po_bundle::tr;
use std::path::{Path, PathBuf};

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
        && (effective_primary_changer_dir(cfg)
            .is_some_and(|p| p.as_path() == Path::new(downloads))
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
/// Whether files can safely be moved into `dir`: it exists, or at least its
/// parent does. If neither does, the drive it lives on is probably not
/// connected, and making the folders would put the files on the wrong disk.
pub fn folder_is_reachable(dir: &Path) -> bool {
    dir.is_dir() || dir.parent().is_some_and(Path::is_dir)
}

/// What `move_favorites` did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct MoveReport {
    pub moved: usize,
    /// Already in the favorites folder.
    pub already: usize,
    /// The file isn't in any of the folders (the user deleted it).
    pub missing: usize,
    /// What went wrong, one message each.
    pub failed: Vec<String>,
}

/// Which way `move_favorites` moves the files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveTo {
    /// Into the favorites folder (which must be switched on).
    Favorites,
    /// Back into the download folder, e.g. after turning the favorites folder off.
    Downloads,
}

/// Move the files named in `names` (the favorites) into the folder `to` says,
/// from wherever they are now. Never replaces a file, and a problem with one
/// file doesn't stop the rest.
pub fn move_favorites(names: &[String], cfg: &DirectoriesConfig, to: MoveTo) -> MoveReport {
    let mut report = MoveReport::default();
    let target_dir = match to {
        MoveTo::Favorites => active_favorites_dir(cfg),
        MoveTo::Downloads => {
            Some(PathBuf::from(cfg.download_dir.trim())).filter(|d| !d.as_os_str().is_empty())
        }
    };
    let Some(target_dir) = target_dir else {
        let why = match to {
            MoveTo::Favorites => tr!("The separate favorites folder is not switched on."),
            MoveTo::Downloads => tr!("There is no download folder set."),
        };
        report.failed.push(why.into());
        return report;
    };
    if !folder_is_reachable(&target_dir) {
        report.failed.push(
            tr!(
                "{folder} can't be reached. Is the drive connected?",
                folder = target_dir.display()
            )
            .into_owned(),
        );
        return report;
    }

    let dirs = image_dirs(cfg);
    for name in names {
        let target = target_dir.join(name);
        if target.is_file() {
            report.already += 1;
            continue;
        }
        let Some(source) = dirs
            .iter()
            .map(|dir| dir.join(name))
            .find(|path| path.is_file())
        else {
            report.missing += 1;
            continue;
        };
        match files::move_file(&source, &target) {
            Ok(()) => report.moved += 1,
            Err(e) => report.failed.push(format!("{name}: {e}")),
        }
    }
    report
}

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
        assert_eq!(
            active_favorites_dir(&cfg()),
            Some(PathBuf::from("/pics/favorites"))
        );
        assert_eq!(
            active_favorites_dir(&DirectoriesConfig {
                separate_favorites_dir: false,
                ..cfg()
            }),
            None
        );
        assert_eq!(
            active_favorites_dir(&DirectoriesConfig {
                favorites_dir: "  ".into(),
                ..cfg()
            }),
            None
        );
    }

    #[test]
    fn the_image_folders_list_favorites_first_even_when_switched_off() {
        assert_eq!(
            image_dirs(&cfg()),
            vec![
                PathBuf::from("/pics/favorites"),
                PathBuf::from("/pics/downloads")
            ]
        );
        let off = DirectoriesConfig {
            separate_favorites_dir: false,
            ..cfg()
        };
        assert_eq!(
            image_dirs(&off).len(),
            2,
            "files left in the favorites folder must stay visible"
        );
        let none = DirectoriesConfig {
            favorites_dir: String::new(),
            ..cfg()
        };
        assert_eq!(image_dirs(&none), vec![PathBuf::from("/pics/downloads")]);
        let same = DirectoriesConfig {
            favorites_dir: "/pics/downloads".into(),
            ..cfg()
        };
        assert_eq!(image_dirs(&same).len(), 1);
    }

    #[test]
    fn the_changer_keeps_using_favorites_when_it_uses_the_downloads() {
        assert_eq!(
            all_changer_dirs(&cfg()),
            vec![
                PathBuf::from("/pics/downloads"),
                PathBuf::from("/pics/favorites")
            ]
        );
    }

    fn folders(name: &str) -> (DirectoriesConfig, PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("wd-dirs-{name}"));
        let _ = std::fs::remove_dir_all(&root);
        let (downloads, favorites) = (root.join("downloads"), root.join("favorites"));
        std::fs::create_dir_all(&downloads).unwrap();
        let cfg = DirectoriesConfig {
            download_dir: downloads.to_string_lossy().into_owned(),
            favorites_dir: favorites.to_string_lossy().into_owned(),
            separate_favorites_dir: true,
            ..DirectoriesConfig::default()
        };
        (cfg, downloads, favorites)
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn favorites_are_moved_counted_and_never_replaced() {
        let (cfg, downloads, favorites) = folders("move");
        std::fs::create_dir_all(&favorites).unwrap();
        std::fs::write(downloads.join("a.jpg"), b"a").unwrap();
        std::fs::write(downloads.join("dup.jpg"), b"downloads copy").unwrap();
        std::fs::write(favorites.join("dup.jpg"), b"favorites copy").unwrap();
        std::fs::write(favorites.join("there.jpg"), b"x").unwrap();

        let report = move_favorites(
            &names(&["a.jpg", "dup.jpg", "there.jpg", "gone.jpg"]),
            &cfg,
            MoveTo::Favorites,
        );
        assert_eq!(
            (report.moved, report.already, report.missing),
            (1, 2, 1),
            "{report:?}"
        );
        assert!(report.failed.is_empty());
        assert!(favorites.join("a.jpg").is_file() && !downloads.join("a.jpg").exists());
        assert_eq!(
            std::fs::read(favorites.join("dup.jpg")).unwrap(),
            b"favorites copy"
        );
        assert!(
            downloads.join("dup.jpg").is_file(),
            "a duplicate is left alone"
        );
    }

    #[test]
    fn one_file_failing_does_not_stop_the_others() {
        let (cfg, downloads, favorites) = folders("partial");
        std::fs::create_dir_all(favorites.join("odd.jpg")).unwrap(); // a folder is in the way
        std::fs::write(downloads.join("odd.jpg"), b"x").unwrap();
        std::fs::write(downloads.join("fine.jpg"), b"x").unwrap();

        let report = move_favorites(&names(&["odd.jpg", "fine.jpg"]), &cfg, MoveTo::Favorites);
        assert_eq!(report.moved, 1);
        assert_eq!(report.failed.len(), 1, "{report:?}");
        assert!(report.failed[0].starts_with("odd.jpg"));
        assert!(downloads.join("odd.jpg").is_file());
    }

    #[test]
    fn favorites_can_be_moved_back_even_after_the_setting_is_turned_off() {
        let (cfg, downloads, favorites) = folders("back");
        std::fs::create_dir_all(&favorites).unwrap();
        std::fs::write(favorites.join("a.jpg"), b"a").unwrap();
        std::fs::write(favorites.join("dup.jpg"), b"favorites copy").unwrap();
        std::fs::write(downloads.join("dup.jpg"), b"downloads copy").unwrap();
        let off = DirectoriesConfig {
            separate_favorites_dir: false,
            ..cfg
        };

        let report = move_favorites(
            &names(&["a.jpg", "dup.jpg", "gone.jpg"]),
            &off,
            MoveTo::Downloads,
        );
        assert_eq!(
            (report.moved, report.already, report.missing),
            (1, 1, 1),
            "{report:?}"
        );
        assert!(downloads.join("a.jpg").is_file() && !favorites.join("a.jpg").exists());
        assert!(
            favorites.join("dup.jpg").is_file(),
            "a duplicate is left alone"
        );
    }

    #[test]
    fn moving_back_needs_a_download_folder() {
        let (cfg, _, _) = folders("no-downloads");
        let none = DirectoriesConfig {
            download_dir: "  ".into(),
            ..cfg
        };
        assert_eq!(
            move_favorites(&names(&["a.jpg"]), &none, MoveTo::Downloads)
                .failed
                .len(),
            1
        );
    }

    #[test]
    fn nothing_moves_when_the_setting_is_off_or_the_drive_is_missing() {
        let (cfg, downloads, _) = folders("refuse");
        std::fs::write(downloads.join("a.jpg"), b"x").unwrap();

        let off = DirectoriesConfig {
            separate_favorites_dir: false,
            ..cfg.clone()
        };
        assert_eq!(
            move_favorites(&names(&["a.jpg"]), &off, MoveTo::Favorites)
                .failed
                .len(),
            1
        );

        let unplugged = DirectoriesConfig {
            favorites_dir: "/definitely/not/here/favorites".into(),
            ..cfg
        };
        let report = move_favorites(&names(&["a.jpg"]), &unplugged, MoveTo::Favorites);
        assert_eq!((report.moved, report.failed.len()), (0, 1));
        assert!(downloads.join("a.jpg").is_file());
        assert!(!Path::new("/definitely").exists());
    }

    #[test]
    fn a_folder_is_reachable_if_it_or_its_parent_exists() {
        let (_, downloads, favorites) = folders("reach");
        assert!(folder_is_reachable(&downloads));
        assert!(folder_is_reachable(&favorites), "the parent exists");
        assert!(!folder_is_reachable(
            &favorites.join("deeper").join("still")
        ));
    }

    #[test]
    fn the_changer_does_not_get_favorites_when_it_uses_other_folders() {
        let own = DirectoriesConfig {
            is_download_primary: false,
            changer_dir: "/pics/mine".into(),
            ..cfg()
        };
        assert_eq!(all_changer_dirs(&own), vec![PathBuf::from("/pics/mine")]);

        let off = DirectoriesConfig {
            separate_favorites_dir: false,
            ..cfg()
        };
        assert_eq!(
            all_changer_dirs(&off),
            vec![PathBuf::from("/pics/downloads")]
        );
    }
}
