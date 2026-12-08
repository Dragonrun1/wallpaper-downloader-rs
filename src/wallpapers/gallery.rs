// src/wallpapers/gallery.rs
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

//! What is in the download folder, joined with what the library knows about it.
//! The folder is the truth: files the library has never heard of (older
//! downloads, pictures you added yourself) are listed too, just without metadata.

use po_bundle::tr;
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use crate::{
    library::{Entry, Library},
    providers::ProviderId,
};

const EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "bmp", "webp"];

#[derive(Debug, Clone)]
pub struct Item {
    pub file: String,
    pub path: PathBuf,
    /// What the library knows, if anything.
    pub entry: Option<Entry>,
    /// When it arrived: the library's date, else the file's modification time (unix seconds).
    pub added: u64,
    pub size: Option<(u32, u32)>,
}

impl Item {
    pub fn provider(&self) -> Option<ProviderId> {
        self.entry.as_ref().map(|e| e.wallpaper.provider)
    }

    pub fn favorite(&self) -> bool {
        self.entry.as_ref().is_some_and(|e| e.favorite)
    }

    /// The image's title, or its file name without the extension.
    pub fn title(&self) -> String {
        self.entry
            .as_ref()
            .and_then(|e| e.wallpaper.title.clone())
            .unwrap_or_else(|| {
                Path::new(&self.file)
                    .file_stem()
                    .map_or_else(|| self.file.clone(), |s| s.to_string_lossy().into_owned())
            })
    }
}

/// Every image in `dir`, newest first.
pub fn scan(dir: &Path, library: &Library) -> Vec<Item> {
    let known: HashMap<&str, &Entry> = library.visible().map(|e| (e.file.as_str(), e)).collect();
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut items: Vec<Item> = entries
        .flatten()
        .filter_map(|dir_entry| {
            let path = dir_entry.path();
            let is_image = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)));
            let meta = dir_entry.metadata().ok().filter(|m| m.is_file())?;
            if !is_image {
                return None;
            }
            let file = path.file_name()?.to_str()?.to_owned();
            let entry = known.get(file.as_str()).map(|e| (*e).clone());

            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            let size = match entry
                .as_ref()
                .and_then(|e| e.wallpaper.width.zip(e.wallpaper.height))
            {
                Some(size) => Some(size),
                None => imagesize::size(&path)
                    .ok()
                    .map(|s| (s.width as u32, s.height as u32)),
            };
            let added = entry.as_ref().map_or(modified, |e| e.added);
            Some(Item {
                file,
                path,
                entry,
                added,
                size,
            })
        })
        .collect();

    items.sort_by(|a, b| b.added.cmp(&a.added).then_with(|| a.file.cmp(&b.file)));
    items
}

/// Every image in all of `dirs`, newest first. If the same file name turns up
/// in more than one folder, the earlier folder wins.
pub fn scan_all(dirs: &[PathBuf], library: &Library) -> Vec<Item> {
    let mut seen = HashSet::new();
    let mut items: Vec<Item> = dirs
        .iter()
        .flat_map(|dir| scan(dir, library))
        .filter(|item| seen.insert(item.file.clone()))
        .collect();
    items.sort_by(|a, b| b.added.cmp(&a.added).then_with(|| a.file.cmp(&b.file)));
    items
}

/// Where an image came from, for filtering.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Source {
    #[default]
    All,
    Provider(ProviderId),
    /// Files the library doesn't know.
    Other,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => tr!("All sources"),
            Self::Provider(id) => id.label(),
            Self::Other => tr!("Other files"),
        }
    }
}

/// The filter choices that make sense for these items: "All sources", the
/// providers that have something, alphabetically, and "Other files" if any.
pub fn sources_present(items: &[Item]) -> Vec<Source> {
    let mut providers: Vec<ProviderId> = items.iter().filter_map(Item::provider).collect();
    providers.sort_by_key(|id| id.label().to_lowercase());
    providers.dedup();

    let mut sources = vec![Source::All];
    sources.extend(providers.into_iter().map(Source::Provider));
    if items.iter().any(|i| i.entry.is_none()) {
        sources.push(Source::Other);
    }
    sources
}

#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub search: String,
    pub favorites_only: bool,
    pub source: Source,
}

impl Filter {
    pub fn matches(&self, item: &Item) -> bool {
        if self.favorites_only && !item.favorite() {
            return false;
        }
        let source_ok = match self.source {
            Source::All => true,
            Source::Provider(id) => item.provider() == Some(id),
            Source::Other => item.entry.is_none(),
        };
        source_ok && self.matches_search(item)
    }

    fn matches_search(&self, item: &Item) -> bool {
        let needle = self.search.trim().to_lowercase();
        if needle.is_empty() {
            return true;
        }
        let mut haystack = vec![item.file.to_lowercase(), item.title().to_lowercase()];
        if let Some(entry) = &item.entry {
            haystack.push(entry.wallpaper.provider.label().to_lowercase());
            haystack.extend(entry.wallpaper.author.iter().map(|a| a.to_lowercase()));
            haystack.extend(entry.wallpaper.tags.iter().map(|t| t.to_lowercase()));
        }
        haystack.iter().any(|h| h.contains(&needle))
    }
}

pub fn filtered<'a>(items: &'a [Item], filter: &Filter) -> Vec<&'a Item> {
    items.iter().filter(|i| filter.matches(i)).collect()
}

// ─── Sorting ────────────────────────────────────────────────────────────────

// Defined in the UI file, so the drop-down and the code share one list. It sorts
// by the date a picture arrived (the library's date, else the file's).
pub use crate::GalleryOrder;

impl GalleryOrder {
    /// Ties are broken by file name, so the order never jumps around.
    pub fn sort(self, items: &mut [Item]) {
        items.sort_by(|a, b| {
            let by_date = match self {
                Self::NewestFirst => b.added.cmp(&a.added),
                Self::OldestFirst => a.added.cmp(&b.added),
            };
            by_date.then_with(|| a.file.cmp(&b.file))
        });
    }
}

// ─── Paging ─────────────────────────────────────────────────────────────────

/// How many pictures one page can show. These are the choices in the
/// "Per page" drop-down, which gets its entries from this list.
pub const PAGE_SIZES: [usize; 3] = [10, 25, 50];

/// Which of `PAGE_SIZES` is used until the person picks another.
pub const DEFAULT_PAGE_SIZE_INDEX: usize = 1;

/// The page size for a drop-down index. An index that isn't in the list
/// gives the default (below zero) or the largest size (past the end).
pub fn page_size_at(index: i32) -> usize {
    let last = PAGE_SIZES.len() - 1;
    PAGE_SIZES[usize::try_from(index).map_or(DEFAULT_PAGE_SIZE_INDEX, |i| i.min(last))]
}

/// At least one page, even when there is nothing to show.
pub fn page_count(total: usize, size: usize) -> usize {
    total.div_ceil(size.max(1)).max(1)
}

/// A page number (counting from 0) that exists.
pub fn clamp_page(page: usize, total: usize, size: usize) -> usize {
    page.min(page_count(total, size) - 1)
}

/// Which items a page holds.
pub fn page_range(page: usize, total: usize, size: usize) -> std::ops::Range<usize> {
    let start = (page * size).min(total);
    start..(start + size).min(total)
}

// ─── Showing the details ────────────────────────────────────────────────────

/// A unix time as `YYYY-MM-DD` (UTC).
pub fn format_date(unix_secs: u64) -> String {
    // Days since 1970-01-01 to a calendar date (Howard Hinnant's algorithm)
    let days = (unix_secs / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

fn push_some(lines: &mut Vec<(&'static str, String)>, label: &'static str, value: Option<String>) {
    if let Some(value) = value.filter(|v| !v.trim().is_empty()) {
        lines.push((label, value));
    }
}

/// Everything known about a picture, as label and value pairs for the preview.
/// Nothing is listed that we don't know.
pub fn detail_lines(item: &Item) -> Vec<(&'static str, String)> {
    let mut lines = vec![(tr!("Title"), item.title())];
    let wallpaper = item.entry.as_ref().map(|e| &e.wallpaper);

    push_some(
        &mut lines,
        tr!("Description"),
        wallpaper.and_then(|w| w.description.clone()),
    );
    lines.push((
        tr!("Source"),
        item.provider()
            .map_or(tr!("Other file"), ProviderId::label)
            .to_owned(),
    ));
    push_some(
        &mut lines,
        tr!("Author"),
        wallpaper.and_then(|w| w.author.clone()),
    );
    push_some(
        &mut lines,
        tr!("Size"),
        item.size.map(|(w, h)| format!("{w}×{h}")),
    );
    lines.push((tr!("Added"), format_date(item.added)));
    push_some(
        &mut lines,
        tr!("Favorites"),
        wallpaper.and_then(|w| w.favorites).map(|n| n.to_string()),
    );
    push_some(
        &mut lines,
        tr!("Rating"),
        wallpaper.and_then(|w| w.rating).map(|r| format!("{r:.1}")),
    );
    push_some(
        &mut lines,
        tr!("Tags"),
        wallpaper
            .filter(|w| !w.tags.is_empty())
            .map(|w| w.tags.join(", ")),
    );
    push_some(
        &mut lines,
        tr!("Page"),
        wallpaper.and_then(|w| w.page_url.clone()),
    );
    push_some(
        &mut lines,
        tr!("Author page"),
        wallpaper.and_then(|w| w.author_url.clone()),
    );
    push_some(
        &mut lines,
        tr!("Image URL"),
        wallpaper.map(|w| w.image_url.clone()),
    );
    push_some(&mut lines, tr!("ID"), wallpaper.map(|w| w.id.clone()));
    lines.push((tr!("File"), item.file.clone()));
    if item.favorite() {
        lines.push((tr!("Favorite"), tr!("Yes").to_owned()));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::Wallpaper;

    fn entry(provider: ProviderId, id: &str, file: &str, added: u64) -> Entry {
        let mut w = Wallpaper::new(provider, id, "https://example.invalid/x.jpg");
        w.title = Some(format!("Title {id}"));
        w.author = Some("Jane".into());
        w.tags = vec!["mountain".into(), "snow".into()];
        w.width = Some(1920);
        w.height = Some(1080);
        Entry {
            wallpaper: w,
            file: file.into(),
            added,
            favorite: false,
            blocked: false,
        }
    }

    /// A temp folder with tiny files named like images.
    fn folder(name: &str, files: &[&str]) -> PathBuf {
        let dir = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for f in files {
            fs::write(dir.join(f), b"not really an image").unwrap();
        }
        dir
    }

    /// Library dates are real timestamps; these are far enough ahead to sort
    /// after the modification time of files the tests create just now.
    const LATER: u64 = 4_000_000_000;

    fn library() -> Library {
        let mut lib = Library::default();
        lib.insert(entry(
            ProviderId::Wallhaven,
            "a",
            "wallhaven_a.jpg",
            LATER + 300,
        ));
        lib.insert(entry(ProviderId::Bing, "b", "bing_b.jpg", LATER + 100));
        let mut blocked = entry(ProviderId::Bing, "gone", "bing_gone.jpg", LATER + 50);
        blocked.blocked = true;
        lib.insert(blocked);
        lib
    }

    #[test]
    fn images_from_every_folder_are_listed_once_with_the_earlier_folder_winning() {
        let favorites = folder("wd-gallery-favs", &["bing_b.jpg", "wallhaven_a.jpg"]);
        let downloads = folder("wd-gallery-dl", &["wallhaven_a.jpg", "mine.png"]);
        let items = scan_all(&[favorites.clone(), downloads.clone()], &library());

        let files: Vec<&str> = items.iter().map(|i| i.file.as_str()).collect();
        assert_eq!(files, vec!["wallhaven_a.jpg", "bing_b.jpg", "mine.png"]);
        assert_eq!(
            items[0].path,
            favorites.join("wallhaven_a.jpg"),
            "the earlier folder wins"
        );
        assert_eq!(items[2].path, downloads.join("mine.png"));
    }

    #[test]
    fn a_missing_folder_does_not_hide_the_others() {
        let downloads = folder("wd-gallery-dl2", &["mine.png"]);
        let items = scan_all(
            &[PathBuf::from("/definitely/not/here"), downloads],
            &library(),
        );
        assert_eq!(items.len(), 1);
    }

    #[test]
    fn the_folder_is_the_truth_and_the_library_adds_detail() {
        let dir = folder(
            "wd-gallery-scan",
            &[
                "wallhaven_a.jpg",
                "bing_b.jpg",
                "mine.png",
                "notes.txt",
                "x.jpg.part",
            ],
        );
        let items = scan(&dir, &library());

        let files: Vec<&str> = items.iter().map(|i| i.file.as_str()).collect();
        assert_eq!(files.len(), 3, "{files:?}"); // no .txt, no .part
        assert_eq!(files, vec!["wallhaven_a.jpg", "bing_b.jpg", "mine.png"]); // newest first

        let tracked = &items[0];
        assert_eq!(tracked.provider(), Some(ProviderId::Wallhaven));
        assert_eq!(tracked.title(), "Title a");
        assert_eq!(tracked.size, Some((1920, 1080)));

        let mine = items.iter().find(|i| i.file == "mine.png").unwrap();
        assert!(mine.entry.is_none());
        assert_eq!(mine.title(), "mine"); // file name without the extension
    }

    #[test]
    fn a_missing_folder_is_just_empty() {
        assert!(scan(Path::new("/definitely/not/here"), &library()).is_empty());
    }

    #[test]
    fn a_blocked_entrys_file_is_shown_as_an_untracked_file_not_hidden() {
        let dir = folder("wd-gallery-blocked", &["bing_gone.jpg"]);
        let items = scan(&dir, &library());
        assert_eq!(items.len(), 1);
        assert!(items[0].entry.is_none());
    }

    #[test]
    fn filters_combine() {
        let dir = folder(
            "wd-gallery-filter",
            &["wallhaven_a.jpg", "bing_b.jpg", "mine.png"],
        );
        let mut lib = library();
        lib.set_favorite(ProviderId::Bing, "b", true);
        let items = scan(&dir, &lib);

        let by = |search: &str, favorites_only, source| {
            let filter = Filter {
                search: search.into(),
                favorites_only,
                source,
            };
            filtered(&items, &filter)
                .iter()
                .map(|i| i.file.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(by("", false, Source::All).len(), 3);
        assert_eq!(by("", true, Source::All), vec!["bing_b.jpg"]);
        assert_eq!(
            by("", false, Source::Provider(ProviderId::Wallhaven)),
            vec!["wallhaven_a.jpg"]
        );
        assert_eq!(by("", false, Source::Other), vec!["mine.png"]);
        assert_eq!(by("SNOW", false, Source::All).len(), 2); // matches tags, case-insensitively
        assert_eq!(by("jane", false, Source::All).len(), 2); // author
        assert_eq!(by("mine", false, Source::All), vec!["mine.png"]); // file name
        assert_eq!(by("snow", true, Source::All), vec!["bing_b.jpg"]);
        assert!(by("nothing like this", false, Source::All).is_empty());
    }

    #[test]
    fn sorting_by_date_either_way() {
        let item = |file: &str, added: u64| Item {
            file: file.into(),
            path: PathBuf::from(file),
            entry: None,
            added,
            size: None,
        };
        let mut items = vec![item("b", 10), item("a", 30), item("c", 20), item("d", 20)];

        GalleryOrder::NewestFirst.sort(&mut items);
        let files: Vec<&str> = items.iter().map(|i| i.file.as_str()).collect();
        assert_eq!(files, vec!["a", "c", "d", "b"]); // c before d: same date, so by name

        GalleryOrder::OldestFirst.sort(&mut items);
        let files: Vec<&str> = items.iter().map(|i| i.file.as_str()).collect();
        assert_eq!(files, vec!["b", "c", "d", "a"]);
    }

    #[test]
    fn paging_arithmetic() {
        assert_eq!(page_count(0, 25), 1); // an empty gallery still has a page
        assert_eq!(page_count(25, 25), 1);
        assert_eq!(page_count(26, 25), 2);
        assert_eq!(page_count(212, 50), 5);
        assert_eq!(clamp_page(9, 212, 50), 4);
        assert_eq!(clamp_page(0, 0, 10), 0);
        assert_eq!(page_range(0, 212, 50), 0..50);
        assert_eq!(page_range(4, 212, 50), 200..212); // the short last page
        assert_eq!(page_range(7, 212, 50), 212..212); // past the end is empty, not a panic
        assert_eq!(page_range(0, 0, 10), 0..0);
    }

    #[test]
    fn dates_are_formatted_in_utc() {
        assert_eq!(format_date(0), "1970-01-01");
        assert_eq!(format_date(951_782_400), "2000-02-29"); // a leap day
        assert_eq!(format_date(1_700_000_000), "2023-11-14"); // 22:13 UTC
        let midnight = 1_699_920_000; // 2023-11-14 00:00:00 UTC
        assert_eq!(format_date(midnight), "2023-11-14");
        assert_eq!(format_date(midnight + 86_399), "2023-11-14");
        assert_eq!(format_date(midnight + 86_400), "2023-11-15");
        assert_eq!(format_date(4_102_444_800), "2100-01-01");
    }

    #[test]
    fn the_details_list_what_is_known_and_nothing_else() {
        crate::i18n::english();
        let dir = folder("wd-gallery-details", &["wallhaven_a.jpg", "mine.png"]);
        let mut lib = library();
        lib.set_favorite(ProviderId::Wallhaven, "a", true);
        let items = scan(&dir, &lib);

        let tracked = items.iter().find(|i| i.file == "wallhaven_a.jpg").unwrap();
        let lines = detail_lines(tracked);
        let get = |label: &str| {
            lines
                .iter()
                .find(|(l, _)| *l == label)
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(get("Title"), Some("Title a"));
        assert_eq!(get("Source"), Some("Wallhaven"));
        assert_eq!(get("Author"), Some("Jane"));
        assert_eq!(get("Size"), Some("1920×1080"));
        assert_eq!(get("Tags"), Some("mountain, snow"));
        assert_eq!(get("ID"), Some("a"));
        assert_eq!(get("Image URL"), Some("https://example.invalid/x.jpg"));
        assert_eq!(get("Favorite"), Some("Yes"));
        assert_eq!(get("Rating"), None); // unknown, so not listed
        assert_eq!(get("Description"), None);

        let untracked = items.iter().find(|i| i.file == "mine.png").unwrap();
        let labels: Vec<&str> = detail_lines(untracked).iter().map(|(l, _)| *l).collect();
        assert_eq!(labels, vec!["Title", "Source", "Added", "File"]);
    }

    #[test]
    fn the_source_choices_only_list_what_is_there() {
        let dir = folder("wd-gallery-sources", &["wallhaven_a.jpg", "bing_b.jpg"]);
        let items = scan(&dir, &library());
        let labels: Vec<_> = sources_present(&items).iter().map(|s| s.label()).collect();
        assert_eq!(
            labels,
            vec!["All sources", "Bing Photo of the Day", "Wallhaven"]
        );

        let dir = folder("wd-gallery-sources2", &["mine.png"]);
        let labels: Vec<_> = sources_present(&scan(&dir, &library()))
            .iter()
            .map(|s| s.label())
            .collect();
        assert_eq!(labels, vec!["All sources", "Other files"]);
    }

    #[test]
    fn the_page_size_follows_the_drop_down_and_stays_inside_the_list() {
        assert_eq!(
            [page_size_at(0), page_size_at(1), page_size_at(2)],
            PAGE_SIZES
        );
        assert_eq!(page_size_at(99), 50, "past the end gives the largest");
        assert_eq!(
            page_size_at(-1),
            PAGE_SIZES[DEFAULT_PAGE_SIZE_INDEX],
            "below zero gives the default"
        );
        assert!(DEFAULT_PAGE_SIZE_INDEX < PAGE_SIZES.len());
    }
}
