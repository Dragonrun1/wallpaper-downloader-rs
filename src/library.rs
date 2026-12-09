// src/library.rs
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

use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{
    files::{self, AppFile},
    providers::{ProviderId, Wallpaper},
};

const FILE: AppFile = AppFile::data("library.json");

/// A downloaded image: its metadata plus where it lives.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    #[serde(flatten)]
    pub wallpaper: Wallpaper,
    /// File name inside the download directory.
    pub file: String,
    /// Unix seconds.
    pub added: u64,
    #[serde(default)]
    pub favorite: bool,
    /// The user got rid of this image: keep the record so it is never fetched again.
    #[serde(default)]
    pub blocked: bool,
}

/// Index of everything downloaded, so providers never fetch the same image
/// twice and the Wallpapers tab can show titles, authors and tags.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    /// The download folder these entries describe.
    dir: Option<String>,
    entries: BTreeMap<String, Entry>,
}

impl Library {
    fn key(provider: ProviderId, id: &str) -> String {
        format!("{}:{id}", provider.key())
    }

    /// Never fails: missing or unreadable means an empty library.
    pub fn load() -> Self {
        let Some(path) = FILE.path() else {
            return Self::default();
        };
        match files::read(&path) {
            Ok(Some(bytes)) => match Self::from_json(&bytes) {
                Ok((library, skipped)) => {
                    if skipped > 0 {
                        eprintln!(
                            "Library: skipped {skipped} entr(ies) that could not be read (e.g. from a removed provider)"
                        );
                    }
                    library
                }
                Err(e) => {
                    eprintln!("Ignoring invalid library {}: {e}", path.display());
                    Self::default()
                }
            },
            Ok(None) => Self::default(),
            Err(e) => {
                eprintln!("Could not read library {}: {e}", path.display());
                Self::default()
            }
        }
    }

    /// Reads the library one entry at a time, so a single entry that can't be
    /// understood (say, one from a provider that has since been removed) is
    /// skipped instead of discarding everything. Also returns how many were skipped.
    fn from_json(bytes: &[u8]) -> Result<(Self, usize), serde_json::Error> {
        #[derive(Deserialize, Default)]
        #[serde(default)]
        struct Raw {
            dir: Option<String>,
            entries: BTreeMap<String, serde_json::Value>,
        }

        let raw: Raw = serde_json::from_slice(bytes)?;
        let mut library = Self {
            dir: raw.dir,
            entries: BTreeMap::new(),
        };
        let mut skipped = 0;
        for (key, value) in raw.entries {
            match serde_json::from_value::<Entry>(value) {
                Ok(entry) => {
                    library.entries.insert(key, entry);
                }
                Err(_) => skipped += 1,
            }
        }
        Ok((library, skipped))
    }

    /// Serializes now and writes in the background (see `files::save_json_later`),
    /// so this is quick even while the lock on the library is held.
    pub fn save(&self) -> io::Result<()> {
        FILE.save_json_later(self)
    }

    pub fn contains(&self, provider: ProviderId, id: &str) -> bool {
        self.entries.contains_key(&Self::key(provider, id))
    }

    pub fn insert(&mut self, entry: Entry) {
        let key = Self::key(entry.wallpaper.provider, &entry.wallpaper.id);
        self.entries.insert(key, entry);
    }

    /// Everything not blocked: what the Wallpapers tab should show.
    pub fn visible(&self) -> impl Iterator<Item = &Entry> {
        self.entries.values().filter(|e| !e.blocked)
    }

    pub fn set_favorite(&mut self, provider: ProviderId, id: &str, favorite: bool) {
        if let Some(e) = self.entries.get_mut(&Self::key(provider, id)) {
            e.favorite = favorite;
        }
    }

    /// Hide an image for good and make sure it is never downloaded again.
    pub fn block(&mut self, provider: ProviderId, id: &str) {
        if let Some(e) = self.entries.get_mut(&Self::key(provider, id)) {
            e.blocked = true;
        }
    }

    /// A library describes one download folder. If the folder changed, the old
    /// entries describe files somewhere else, so drop them (nothing on disk is
    /// touched) and start fresh. Returns true if that happened.
    pub fn bind_dir(&mut self, dir: &Path) -> bool {
        let key = dir.to_string_lossy().into_owned();
        match self.dir.as_deref() {
            Some(current) if current != key => {
                self.entries.clear();
                self.dir = Some(key);
                true
            }
            Some(_) => false,
            None => {
                self.dir = Some(key);
                false
            }
        }
    }

    /// Entries whose file is in none of `dirs` any more (the user deleted it)
    /// become blocked, so the image isn't downloaded again. Returns how many
    /// were newly blocked. Does nothing if any of the folders is missing, so
    /// an unplugged drive can't block everything.
    pub fn prune(&mut self, dirs: &[PathBuf]) -> usize {
        if dirs.is_empty() || dirs.iter().any(|d| !d.is_dir()) {
            return 0;
        }
        let mut blocked = 0;
        for e in self.entries.values_mut() {
            if !e.blocked && !dirs.iter().any(|d| d.join(&e.file).is_file()) {
                e.blocked = true;
                blocked += 1;
            }
        }
        blocked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, file: &str) -> Entry {
        Entry {
            wallpaper: Wallpaper::new(ProviderId::Wallhaven, id, "https://example.invalid/x.jpg"),
            file: file.to_owned(),
            added: 0,
            favorite: false,
            blocked: false,
        }
    }

    #[test]
    fn prune_blocks_missing_files_but_keeps_the_record() {
        let dir = std::env::temp_dir().join("wd-library-test");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("present.jpg"), b"x").unwrap();

        let mut lib = Library::default();
        lib.insert(entry("a", "present.jpg"));
        lib.insert(entry("b", "gone.jpg"));

        assert_eq!(lib.prune(std::slice::from_ref(&dir)), 1);
        assert!(lib.contains(ProviderId::Wallhaven, "b")); // still known: never re-downloaded
        assert_eq!(lib.visible().count(), 1);
        assert_eq!(lib.prune(&[dir]), 0); // idempotent
    }

    #[test]
    fn prune_looks_in_every_folder_and_skips_when_one_is_missing() {
        let favorites = std::env::temp_dir().join("wd-library-favs");
        let downloads = std::env::temp_dir().join("wd-library-dl");
        for d in [&favorites, &downloads] {
            let _ = std::fs::remove_dir_all(d);
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(favorites.join("fav.jpg"), b"x").unwrap();
        std::fs::write(downloads.join("kept.jpg"), b"x").unwrap();

        let mut lib = Library::default();
        lib.insert(entry("fav", "fav.jpg"));
        lib.insert(entry("kept", "kept.jpg"));
        lib.insert(entry("gone", "gone.jpg"));

        let unplugged = PathBuf::from("/definitely/not/here");
        assert_eq!(
            lib.prune(&[favorites.clone(), unplugged, downloads.clone()]),
            0
        );
        assert_eq!(
            lib.prune(&[favorites, downloads]),
            1,
            "only the file that is nowhere"
        );
        assert_eq!(lib.visible().count(), 2);
    }

    #[test]
    fn a_changed_folder_starts_a_fresh_library_instead_of_blocking_everything() {
        let mut lib = Library::default();
        assert!(!lib.bind_dir(Path::new("/pictures/a"))); // first folder: just remembered
        lib.insert(entry("x", "x.jpg"));
        assert!(!lib.bind_dir(Path::new("/pictures/a"))); // same folder: nothing happens
        assert_eq!(lib.visible().count(), 1);

        assert!(lib.bind_dir(Path::new("/pictures/b"))); // different folder
        assert!(lib.entries.is_empty());
        assert!(!lib.contains(ProviderId::Wallhaven, "x")); // not blocked, just not tracked here
    }

    #[test]
    fn an_entry_from_a_removed_provider_is_skipped_not_fatal() {
        let mut lib = Library::default();
        lib.insert(entry("keep", "keep.jpg"));
        let mut json: serde_json::Value = serde_json::to_value(&lib).unwrap();
        // an entry whose provider no longer exists, next to the good one
        let mut gone = json["entries"]["wallhaven:keep"].clone();
        gone["provider"] = "unsplash".into();
        gone["id"] = "old".into();
        json["entries"]["unsplash:old"] = gone;
        // and one that is simply malformed
        json["entries"]["wallhaven:broken"] = serde_json::json!({"nonsense": true});

        let (loaded, skipped) = Library::from_json(json.to_string().as_bytes()).unwrap();
        assert_eq!(skipped, 2);
        assert_eq!(loaded.entries.len(), 1);
        assert!(loaded.contains(ProviderId::Wallhaven, "keep"));
    }

    #[test]
    fn a_library_that_is_not_json_at_all_is_still_an_error() {
        assert!(Library::from_json(b"not json").is_err());
        assert!(Library::from_json(b"{}").unwrap().0.entries.is_empty());
    }

    #[test]
    fn prune_ignores_a_missing_directory() {
        let mut lib = Library::default();
        lib.insert(entry("a", "present.jpg"));
        assert_eq!(lib.prune(&[PathBuf::from("/definitely/not/here")]), 0);
        assert_eq!(lib.visible().count(), 1);
    }

    #[test]
    fn a_blocked_image_is_still_known_so_it_is_not_downloaded_again() {
        let mut lib = Library::default();
        lib.insert(entry("a", "a.jpg"));
        lib.insert(entry("b", "b.jpg"));
        lib.block(ProviderId::Wallhaven, "b");
        assert!(lib.contains(ProviderId::Wallhaven, "b"));
        assert_eq!(lib.visible().count(), 1);
        lib.set_favorite(ProviderId::Wallhaven, "b", true);
        assert!(lib.entries.values().any(|e| e.blocked && e.favorite));
    }
}
