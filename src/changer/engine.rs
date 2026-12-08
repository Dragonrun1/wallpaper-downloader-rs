// src/changer/engine.rs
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

use po_bundle::tr;
use std::{cell::RefCell, collections::HashMap, path::Path};

use super::{
    images::{self, Image},
    state::State,
};
use crate::config::{ChangeOrder, ChangerConfig, MonitorMode};
use more_wallpapers::{Mode, WallpaperBuilder};

/// What the desktop looks like after a change.
#[derive(Debug, Clone)]
pub struct Outcome {
    /// Screen name -> wallpaper path, for every screen the app has set.
    pub by_screen: HashMap<String, String>,
    /// One wallpaper shared by every screen, if that's what was applied.
    pub shared: Option<String>,
}

impl Outcome {
    /// The wallpaper a screen now shows: its own, else the one shared by all screens.
    pub fn wallpaper_for(&self, screen: &str) -> Option<&str> {
        self.by_screen
            .get(screen)
            .or(self.shared.as_ref())
            .map(String::as_str)
    }
}

pub struct Engine {
    per_screen: bool,
    /// Last image used, so sequential order continues where it left off.
    last: RefCell<Option<String>>,
    /// What each screen currently shows, for screens that are left unchanged.
    applied: RefCell<HashMap<String, String>>,
}

impl Engine {
    pub fn new(state: State) -> Self {
        // If detection fails, assume per-screen works and let the real call report errors
        let per_screen = WallpaperBuilder::new()
            .map(|b| b.environment().support_various_wallpaper())
            .unwrap_or(true);
        Self {
            per_screen,
            last: RefCell::new(state.last),
            applied: RefCell::new(state.screens.into_iter().collect()),
        }
    }

    pub fn per_screen_supported(&self) -> bool {
        self.per_screen
    }

    fn save_state(&self) {
        let state = State {
            last: self.last.borrow().clone(),
            screens: self
                .applied
                .borrow()
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        };
        if let Err(e) = state.save() {
            eprintln!("Could not save state: {e}");
        }
    }

    /// Re-apply the saved wallpapers (e.g. at startup).
    pub fn restore(&self) -> Result<Outcome, String> {
        let usable: HashMap<String, String> = self
            .applied
            .borrow()
            .iter()
            .filter(|(_, path)| Path::new(path.as_str()).is_file())
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let Some(fallback) = usable.values().next().cloned() else {
            return Err(tr!("No saved wallpapers to restore").into());
        };

        WallpaperBuilder::new()
            .map_err(|e| e.to_string())?
            .set_wallpapers(|screen| {
                let path = usable
                    .get(&screen.name)
                    .cloned()
                    .or_else(|| screen.wallpaper.as_ref().map(|p| p.to_string()))
                    .unwrap_or_else(|| fallback.clone());
                (path, screen.mode.unwrap_or_default())
            })
            .map_err(|e| e.to_string())?;

        Ok(Outcome {
            by_screen: usable,
            shared: None,
        })
    }

    /// Pick the next image(s) from `dirs` (the Changer's folders) and apply them.
    pub fn change(&self, cfg: &ChangerConfig, dirs: &[String]) -> Result<Outcome, String> {
        let images = images::scan(dirs);
        if images.is_empty() {
            return Err(tr!("No images found in the selected directories").into());
        }

        let monitor_mode = if self.per_screen {
            cfg.monitor_mode
        } else {
            MonitorMode::SameOnAll
        };
        let builder = WallpaperBuilder::new().map_err(|e| e.to_string())?;
        let targets = target_screens(&builder, monitor_mode)?;
        let pick_count = if monitor_mode == MonitorMode::DifferentPerMonitor {
            targets.len()
        } else {
            1
        };
        let picks = self.pick(images, cfg.order, pick_count);

        self.apply(
            builder,
            &targets,
            &picks,
            monitor_mode == MonitorMode::SameOnAll,
        )
    }

    /// Use one specific image, on every screen or just the primary one.
    pub fn set_image(&self, path: &str, primary_only: bool) -> Result<Outcome, String> {
        if !Path::new(path).is_file() {
            return Err(tr!("{path} no longer exists", path = path).into_owned());
        }
        let builder = WallpaperBuilder::new().map_err(|e| e.to_string())?;
        let mode = if primary_only && self.per_screen {
            MonitorMode::PrimaryOnly
        } else {
            MonitorMode::SameOnAll
        };
        let targets = target_screens(&builder, mode)?;

        let outcome = self.apply(
            builder,
            &targets,
            &[path.to_owned()],
            mode == MonitorMode::SameOnAll,
        )?;
        *self.last.borrow_mut() = Some(path.to_owned());
        self.save_state();
        Ok(outcome)
    }

    /// Give the target screens their pictures and leave the others as they are.
    fn apply(
        &self,
        builder: WallpaperBuilder,
        targets: &[usize],
        picks: &[String],
        shared: bool,
    ) -> Result<Outcome, String> {
        let mut index = 0usize;
        let mut assigned: Vec<(String, String)> = Vec::new();
        builder
            .set_wallpapers(|screen| {
                let target = targets.iter().position(|&t| t == index);
                index += 1;

                let (path, mode) = match target {
                    Some(n) => (picks[n % picks.len()].clone(), Mode::default()),
                    // Not changing this screen: reuse what it already shows
                    None => {
                        let current = screen
                            .wallpaper
                            .as_ref()
                            .map(|p| p.to_string())
                            .or_else(|| self.applied.borrow().get(&screen.name).cloned())
                            .unwrap_or_else(|| picks[0].clone());
                        (current, screen.mode.unwrap_or_default())
                    }
                };
                assigned.push((screen.name.clone(), path.clone()));
                (path, mode)
            })
            .map_err(|e| e.to_string())?;

        // Only remember it once the desktop accepted it
        self.applied.borrow_mut().extend(assigned);
        self.save_state();
        Ok(Outcome {
            by_screen: self.applied.borrow().clone(),
            shared: shared.then(|| picks[0].clone()),
        })
    }

    /// The next picture(s) to use. Remembers the last one so dated orders carry on from it.
    fn pick(&self, mut images: Vec<Image>, order: ChangeOrder, count: usize) -> Vec<String> {
        let last = self.last.borrow().clone();
        let chosen = images::choose(&mut images, order, last.as_deref(), count);
        let picks: Vec<String> = chosen.into_iter().map(|i| images[i].path.clone()).collect();
        *self.last.borrow_mut() = picks.last().cloned();
        picks
    }
}

/// Indices (into the builder's screen list) that should get a new wallpaper.
fn target_screens(builder: &WallpaperBuilder, mode: MonitorMode) -> Result<Vec<usize>, String> {
    let screens = builder.screens();
    if screens.is_empty() {
        return Err(tr!("No screens detected").into());
    }

    let active: Vec<usize> = (0..screens.len()).filter(|&i| screens[i].active).collect();
    match mode {
        MonitorMode::DifferentPerMonitor | MonitorMode::SameOnAll => {
            Ok(if active.is_empty() { vec![0] } else { active })
        }
        MonitorMode::PrimaryOnly => {
            let primary_name = crate::screens::detect()
                .into_iter()
                .find(|s| s.primary)
                .map(|s| s.name);
            let by_name = screens
                .iter()
                .position(|s| s.active && Some(&s.name) == primary_name.as_ref());
            Ok(vec![by_name.or(active.first().copied()).unwrap_or(0)])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outcome(shared: Option<&str>) -> Outcome {
        Outcome {
            by_screen: HashMap::from([("A".to_string(), "/pics/a.jpg".to_string())]),
            shared: shared.map(str::to_owned),
        }
    }

    #[test]
    fn a_screen_shows_its_own_wallpaper_first() {
        assert_eq!(
            outcome(Some("/pics/all.jpg")).wallpaper_for("A"),
            Some("/pics/a.jpg")
        );
    }

    #[test]
    fn other_screens_fall_back_to_the_shared_wallpaper() {
        assert_eq!(
            outcome(Some("/pics/all.jpg")).wallpaper_for("B"),
            Some("/pics/all.jpg")
        );
        assert_eq!(outcome(None).wallpaper_for("B"), None);
    }
}
