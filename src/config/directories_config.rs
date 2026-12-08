// src/config/directories_config.rs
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

use directories::UserDirs;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DirectoriesConfig {
    pub download_dir: String,
    pub max_size_mb: u64,
    pub is_download_primary: bool,
    pub changer_dir: String,
    pub extra_changer_dirs: Vec<String>,
    pub separate_favorites_dir: bool,
    pub favorites_dir: String,
}

impl Default for DirectoriesConfig {
    fn default() -> Self {
        Self {
            download_dir: default_download_dir(),
            max_size_mb: 1024,
            is_download_primary: true,
            changer_dir: String::new(),
            extra_changer_dirs: Vec::new(),
            separate_favorites_dir: false,
            favorites_dir: String::new(),
        }
    }
}

/// `<Pictures>/wallpapers`, using the platform's own Pictures folder
/// (XDG on Linux, including localized names, plus Windows and macOS).
pub fn default_wallpaper_dir() -> Option<PathBuf> {
    UserDirs::new()?.picture_dir().map(|p| p.join("wallpapers"))
}

fn default_download_dir() -> String {
    default_wallpaper_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}
