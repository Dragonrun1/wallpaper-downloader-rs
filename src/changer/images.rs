// src/changer/images.rs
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

//! Finding the pictures to change between, and choosing the next one.

use std::{fs, time::SystemTime};

use crate::{config::ChangeOrder, media};

pub struct Image {
    pub path: String,
    pub modified: SystemTime,
}

/// Non-recursive scan; skips unreadable directories and non-UTF-8 paths.
/// Sorted by path, and a picture found through two overlapping folders counts once.
pub fn scan(dirs: &[String]) -> Vec<Image> {
    let mut out = Vec::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(path_str) = path.to_str() else {
                continue;
            };
            let Ok(meta) = entry.metadata() else { continue };
            if !media::is_image(&path) || !meta.is_file() {
                continue;
            }
            out.push(Image {
                path: path_str.to_owned(),
                modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            });
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out.dedup_by(|a, b| a.path == b.path);
    out
}

/// Which pictures to use next, as indices into `images`, which this reorders
/// by date for the two date orders. `last` is the picture used before: the
/// dated orders carry on after it (wrapping round), and random avoids
/// repeating it first when there is a choice.
pub fn choose(
    images: &mut [Image],
    order: ChangeOrder,
    last: Option<&str>,
    count: usize,
) -> Vec<usize> {
    match order {
        ChangeOrder::OldestToNewest => images.sort_by_key(|i| i.modified),
        ChangeOrder::NewestToOldest => images.sort_by_key(|i| std::cmp::Reverse(i.modified)),
        ChangeOrder::Random => {}
    }
    if images.is_empty() {
        return Vec::new();
    }

    let last_index = last.and_then(|l| images.iter().position(|i| i.path == l));
    match order {
        ChangeOrder::Random => random_indices(images.len(), last_index, count),
        _ => sequential_indices(images.len(), last_index, count),
    }
}

fn random_indices(len: usize, last_index: Option<usize>, count: usize) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..len).collect();
    fastrand::shuffle(&mut indices);
    if len > 1 && Some(indices[0]) == last_index {
        indices.swap(0, len - 1);
    }
    indices.into_iter().cycle().take(count).collect()
}

fn sequential_indices(len: usize, last_index: Option<usize>, count: usize) -> Vec<usize> {
    let start = last_index.map_or(0, |i| i + 1);
    (0..count).map(|n| (start + n) % len).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{path::PathBuf, time::Duration};

    fn image(path: &str, age_secs: u64) -> Image {
        // a larger `age_secs` means an older picture
        Image {
            path: path.into(),
            modified: SystemTime::UNIX_EPOCH + Duration::from_secs(10_000 - age_secs),
        }
    }

    /// Oldest to newest: a, b, c.
    fn three() -> Vec<Image> {
        vec![image("c", 1), image("a", 3), image("b", 2)]
    }

    fn paths(images: &[Image], indices: &[usize]) -> Vec<String> {
        indices.iter().map(|&i| images[i].path.clone()).collect()
    }

    #[test]
    fn oldest_to_newest_carries_on_after_the_last_one_and_wraps() {
        let mut images = three();
        let picks = choose(&mut images, ChangeOrder::OldestToNewest, None, 1);
        assert_eq!(paths(&images, &picks), vec!["a"]);

        let picks = choose(&mut images, ChangeOrder::OldestToNewest, Some("a"), 1);
        assert_eq!(paths(&images, &picks), vec!["b"]);

        let picks = choose(&mut images, ChangeOrder::OldestToNewest, Some("c"), 1);
        assert_eq!(paths(&images, &picks), vec!["a"]); // wrapped

        let picks = choose(&mut images, ChangeOrder::OldestToNewest, Some("b"), 3);
        assert_eq!(paths(&images, &picks), vec!["c", "a", "b"]);
    }

    #[test]
    fn newest_to_oldest_runs_the_other_way() {
        let mut images = three();
        let picks = choose(&mut images, ChangeOrder::NewestToOldest, None, 2);
        assert_eq!(paths(&images, &picks), vec!["c", "b"]);
        let picks = choose(&mut images, ChangeOrder::NewestToOldest, Some("b"), 1);
        assert_eq!(paths(&images, &picks), vec!["a"]);
    }

    #[test]
    fn an_unknown_last_picture_starts_from_the_beginning() {
        let mut images = three();
        let picks = choose(&mut images, ChangeOrder::OldestToNewest, Some("gone"), 1);
        assert_eq!(paths(&images, &picks), vec!["a"]);
    }

    #[test]
    fn random_never_repeats_the_last_picture_first() {
        for _ in 0..200 {
            let mut images = three();
            let picks = choose(&mut images, ChangeOrder::Random, Some("b"), 1);
            assert_eq!(picks.len(), 1);
            assert_ne!(images[picks[0]].path, "b");
        }
    }

    #[test]
    fn random_with_a_single_picture_still_picks_it() {
        let mut images = vec![image("only", 1)];
        let picks = choose(&mut images, ChangeOrder::Random, Some("only"), 1);
        assert_eq!(picks, vec![0]);
    }

    #[test]
    fn asking_for_more_than_there_are_cycles_through_them() {
        let mut images = vec![image("a", 2), image("b", 1)];
        let picks = choose(&mut images, ChangeOrder::Random, None, 5);
        assert_eq!(picks.len(), 5);
        assert!(picks.iter().all(|&i| i < 2));
        let picks = choose(&mut images, ChangeOrder::OldestToNewest, None, 5);
        assert_eq!(paths(&images, &picks), vec!["a", "b", "a", "b", "a"]);
    }

    #[test]
    fn nothing_to_choose_from_gives_nothing() {
        assert!(choose(&mut [], ChangeOrder::Random, None, 3).is_empty());
        assert!(choose(&mut [], ChangeOrder::OldestToNewest, Some("x"), 3).is_empty());
    }

    #[test]
    fn scanning_finds_pictures_once_and_in_order() {
        let dir = std::env::temp_dir().join("wd-changer-scan");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub")).unwrap();
        for name in ["b.jpg", "a.PNG", "notes.txt", "c.webp.part"] {
            fs::write(dir.join(name), b"x").unwrap();
        }
        fs::write(dir.join("sub").join("deep.jpg"), b"x").unwrap(); // not recursive

        let here = dir.to_string_lossy().into_owned();
        let found = scan(&[here.clone(), here, "/definitely/not/here".into()]);
        let names: Vec<PathBuf> = found
            .iter()
            .map(|i| PathBuf::from(&i.path).file_name().unwrap().into())
            .collect();
        assert_eq!(names, vec![PathBuf::from("a.PNG"), PathBuf::from("b.jpg")]);
    }
}
