// src/media.rs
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

//! What counts as a picture the app can use.

use std::path::Path;

pub const EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "bmp", "webp"];

/// Does the file name say it is a picture we handle? Case doesn't matter.
pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_recognised_by_extension_in_any_case() {
        for name in ["a.jpg", "a.JPEG", "dir/b.Png", "c.webp", "d.bmp"] {
            assert!(is_image(Path::new(name)), "{name}");
        }
        for name in ["a.txt", "a.jpg.part", "jpg", "noextension", "a.gif", ""] {
            assert!(!is_image(Path::new(name)), "{name}");
        }
    }
}
