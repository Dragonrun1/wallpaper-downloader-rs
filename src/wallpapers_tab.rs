// src/wallpapers_tab.rs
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

//! The Wallpapers tab: a paged grid of what is in the download folder, with
//! the library's details alongside, a large preview of one picture, and the
//! actions on it.

use po_bundle::tr;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex},
};

use slint::{
    ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, SharedString, VecModel,
    Weak,
};

use crate::{
    DetailLine, GalleryItem, MainWindow, PreviewWindow, WallpapersState,
    changer_tab::Changer,
    directories::{active_favorites_dir, folder_is_reachable, image_dirs},
    files,
    library::Library,
    saver::Saver,
    wallpapers::{
        gallery::{
            self, DEFAULT_PAGE_SIZE_INDEX, Filter, GalleryOrder, Item, PAGE_SIZES, Source,
            page_size_at,
        },
        thumbs::{self, Kind},
    },
    window_state::GalleryView,
};

/// How many threads make thumbnails. Few, because decoding a large picture takes a lot of memory.
const THUMB_WORKERS: usize = 2;

thread_local! {
    /// Lets the work finished on other threads find the gallery again on the UI thread.
    static GALLERY: RefCell<Option<Rc<Gallery>>> = const { RefCell::new(None) };
}

#[derive(Default)]
struct PreviewHost {
    window: RefCell<Option<Rc<PreviewWindow>>>,
}

impl PreviewHost {
    fn with_window(&self, action: impl FnOnce(&PreviewWindow)) {
        if let Some(preview) = self.window.borrow().as_ref() {
            action(preview);
        }
    }

    fn sync(
        &self,
        main_window: &MainWindow,
        gallery: &Rc<Gallery>,
        index: i32,
        item: Option<GalleryItem>,
        show: bool,
    ) {
        let state = main_window.global::<WallpapersState>();
        state.set_selected(index);
        state.set_previewing(show);

        if !show {
            self.hide();
            return;
        }

        let Some(item) = item else {
            return;
        };

        let preview = {
            let mut slot = self.window.borrow_mut();
            match slot.as_ref() {
                Some(existing) => existing.clone(),
                None => {
                    let created =
                        Rc::new(PreviewWindow::new().expect("failed to create PreviewWindow"));
                    let preview_state = created.global::<WallpapersState>();
                    wire(&preview_state, gallery);
                    *slot = Some(created.clone());
                    created
                }
            }
        };

        preview.set_item(item);
        preview.set_index(index);
        let _ = preview.show();
    }

    fn hide(&self) {
        if let Some(preview) = self.window.borrow().as_ref() {
            let _ = preview.hide();
        }
    }
}

struct Gallery {
    window: Weak<MainWindow>,
    saver: Rc<Saver>,
    library: Arc<Mutex<Library>>,
    changer: Rc<Changer>,
    preview_host: PreviewHost,
    /// Everything in the folder.
    items: RefCell<Vec<Item>>,
    /// What passes the filters, in order: all pages.
    filtered: RefCell<Vec<Item>>,
    /// The current page.
    visible: RefCell<Vec<Item>>,
    /// The page shown, counting from 0, and the page size it was worked out with.
    page: Cell<usize>,
    page_size: Cell<usize>,
    sources: RefCell<Vec<Source>>,
    model: Rc<VecModel<GalleryItem>>,
    source_options: Rc<VecModel<SharedString>>,
    /// Thumbnails of the current page only, to keep memory small.
    thumbs: RefCell<HashMap<String, Image>>,
    selected_file: RefCell<Option<String>>,
    previewing: Cell<bool>,
    /// The large preview of the selected picture, once loaded.
    preview: RefCell<Option<(String, Image)>>,
}

pub fn setup(
    window: &MainWindow,
    saver: &Rc<Saver>,
    library: Arc<Mutex<Library>>,
    changer: Rc<Changer>,
    view: &GalleryView,
) {
    let gallery = Rc::new(Gallery {
        window: window.as_weak(),
        saver: saver.clone(),
        library,
        changer,
        preview_host: PreviewHost::default(),
        items: RefCell::default(),
        filtered: RefCell::default(),
        visible: RefCell::default(),
        page: Cell::new(0),
        page_size: Cell::new(PAGE_SIZES[DEFAULT_PAGE_SIZE_INDEX]),
        sources: RefCell::default(),
        model: Rc::default(),
        source_options: Rc::default(),
        thumbs: RefCell::default(),
        selected_file: RefCell::default(),
        previewing: Cell::new(false),
        preview: RefCell::default(),
    });

    let state = window.global::<WallpapersState>();
    state.set_items(ModelRc::from(gallery.model.clone()));
    state.set_source_options(ModelRc::from(gallery.source_options.clone()));
    let sizes: Vec<SharedString> = PAGE_SIZES.iter().map(|n| n.to_string().into()).collect();
    state.set_page_size_options(ModelRc::new(VecModel::from(sizes)));
    state.set_page_size_index(view.page_size_index.clamp(0, PAGE_SIZES.len() as i32 - 1));
    state.set_sort_order(view.sort_order);
    state.set_favorites_only(view.favorites_only);
    wire(&state, &gallery);

    GALLERY.with(|cell| *cell.borrow_mut() = Some(gallery.clone()));
    gallery.refresh();
    crate::i18n::on_language_change(refresh_texts);
}

/// Set the gallery's text again after a language change: the source names,
/// the summary, and the open preview's details are all made in Rust.
fn refresh_texts() {
    with_gallery(|g| {
        g.say("");
        g.refresh();
    });
}

/// Look at the folder again. Safe to call from the UI thread whenever something may have changed.
pub fn refresh_gallery() {
    with_gallery(Gallery::refresh);
}

fn with_gallery(action: impl FnOnce(&Gallery)) {
    GALLERY.with(|cell| {
        if let Some(gallery) = cell.borrow().as_ref() {
            action(gallery);
        }
    });
}

fn wire(state: &WallpapersState<'_>, gallery: &Rc<Gallery>) {
    wire_listing(state, gallery);
    wire_paging(state, gallery);
    wire_preview(state, gallery);
    wire_actions(state, gallery);
}

fn wire_listing(state: &WallpapersState<'_>, gallery: &Rc<Gallery>) {
    let g = gallery.clone();
    state.on_refresh(move || g.refresh());
    let g = gallery.clone();
    state.on_filters_changed(move || g.filters_changed());
    let g = gallery.clone();
    state.on_open_folder(move || g.open_folder());
}

fn wire_paging(state: &WallpapersState<'_>, gallery: &Rc<Gallery>) {
    let g = gallery.clone();
    state.on_go_to_page(move |n| g.go_to_page(n));
    let g = gallery.clone();
    state.on_step_page(move |delta| g.step_page(delta));
    let g = gallery.clone();
    state.on_page_size_changed(move || g.page_size_changed());
}

fn wire_preview(state: &WallpapersState<'_>, gallery: &Rc<Gallery>) {
    let g = gallery.clone();
    state.on_open_preview(move |i| g.open_preview(i));
    let g = gallery.clone();
    state.on_close_preview(move || g.close_preview());
    let g = gallery.clone();
    state.on_step_preview(move |delta| g.step_preview(delta));
}

fn wire_actions(state: &WallpapersState<'_>, gallery: &Rc<Gallery>) {
    let g = gallery.clone();
    state.on_toggle_favorite(move |i| g.toggle_favorite(i));
    let g = gallery.clone();
    state.on_set_wallpaper(move |i, primary_only| g.set_wallpaper(i, primary_only));
    let g = gallery.clone();
    state.on_delete_item(move |i| g.delete(i));
    let g = gallery.clone();
    state.on_open_page(move |i| {
        g.open_link(i, |item| item.entry.as_ref()?.wallpaper.page_url.clone())
    });
    let g = gallery.clone();
    state.on_open_author(move |i| {
        g.open_link(i, |item| item.entry.as_ref()?.wallpaper.author_url.clone())
    });
}

/// A thumbnail finished on a worker thread.
fn thumb_ready(file: String, buffer: SharedPixelBuffer<Rgba8Pixel>) {
    with_gallery(|gallery| gallery.accept_thumb(file, Image::from_rgba8(buffer)));
}

/// A preview finished on a worker thread.
fn preview_ready(file: String, buffer: SharedPixelBuffer<Rgba8Pixel>) {
    with_gallery(|gallery| gallery.accept_preview(file, Image::from_rgba8(buffer)));
}

fn buffer_from(thumb: &thumbs::Thumb) -> SharedPixelBuffer<Rgba8Pixel> {
    SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&thumb.rgba, thumb.width, thumb.height)
}

fn size_text(item: &Item) -> String {
    item.size
        .map_or_else(String::new, |(w, h)| format!("{w}×{h}"))
}

impl Gallery {
    fn state<'a>(&self, window: &'a MainWindow) -> WallpapersState<'a> {
        window.global::<WallpapersState>()
    }

    /// Run something against the UI state, if the window is still there.
    fn with_state(&self, action: impl FnOnce(&WallpapersState<'_>)) {
        if let Some(window) = self.window.upgrade() {
            action(&self.state(&window));
        }
    }

    fn download_dir(&self) -> PathBuf {
        PathBuf::from(self.saver.directories().download_dir)
    }

    fn say(&self, text: impl Into<SharedString>) {
        let text = text.into();
        self.preview_host
            .with_window(|p| p.set_status(text.clone()));
        self.with_state(|state| state.set_status(text));
    }

    // ─── Building what is shown ─────────────────────────────────────────────

    fn row_for(&self, item: &Item) -> GalleryItem {
        let thumbs = self.thumbs.borrow();
        let wallpaper = item.entry.as_ref().map(|e| &e.wallpaper);
        GalleryItem {
            key: item.file.as_str().into(),
            thumb: thumbs.get(&item.file).cloned().unwrap_or_default(),
            has_thumb: thumbs.contains_key(&item.file),
            title: item.title().into(),
            source: item
                .provider()
                .map_or(tr!("Other file"), |id| id.label())
                .into(),
            size: size_text(item).into(),
            author: wallpaper
                .and_then(|w| w.author.clone())
                .unwrap_or_default()
                .into(),
            tags: wallpaper
                .map(|w| w.tags.join(", "))
                .unwrap_or_default()
                .into(),
            favorite: item.favorite(),
            tracked: item.entry.is_some(),
            has_page: wallpaper.is_some_and(|w| w.page_url.is_some()),
            has_author_link: wallpaper.is_some_and(|w| w.author_url.is_some()),
        }
    }

    /// Reread the folder, tidy the thumbnail cache, then redo the filters.
    fn refresh(&self) {
        let dirs = image_dirs(&self.saver.directories());
        let items = gallery::scan_all(&dirs, &self.library.lock().unwrap());

        if let Some(cache) = thumbs::cache_dir() {
            let live: Vec<PathBuf> = items.iter().map(|i| i.path.clone()).collect();
            thumbs::prune(&cache, &live);
        }

        *self.items.borrow_mut() = items;
        self.rebuild_sources();
        self.recompute();
    }

    /// The source drop-down only lists what is actually in the folder.
    fn rebuild_sources(&self) {
        let current = self.current_filter().source;
        let sources = gallery::sources_present(&self.items.borrow());
        let index = sources.iter().position(|s| *s == current).unwrap_or(0);

        self.source_options.set_vec(
            sources
                .iter()
                .map(|s| SharedString::from(s.label()))
                .collect::<Vec<_>>(),
        );
        *self.sources.borrow_mut() = sources;
        self.with_state(|state| state.set_source_index(index as i32));
    }

    fn current_filter(&self) -> Filter {
        let Some(window) = self.window.upgrade() else {
            return Filter::default();
        };
        let state = self.state(&window);
        let source = usize::try_from(state.get_source_index())
            .ok()
            .and_then(|i| self.sources.borrow().get(i).copied())
            .unwrap_or_default();
        Filter {
            search: state.get_search().to_string(),
            favorites_only: state.get_favorites_only(),
            source,
        }
    }

    fn requested_page_size(&self) -> usize {
        let index = self
            .window
            .upgrade()
            .map_or(-1, |w| self.state(&w).get_page_size_index());
        page_size_at(index)
    }

    fn filters_changed(&self) {
        self.page.set(0);
        self.recompute();
    }

    /// Work out which items match the filters, then show the current page of them.
    fn recompute(&self) {
        let filter = self.current_filter();
        let mut filtered: Vec<Item> = gallery::filtered(&self.items.borrow(), &filter)
            .into_iter()
            .cloned()
            .collect();
        self.current_sort().sort(&mut filtered);
        *self.filtered.borrow_mut() = filtered;
        self.show_page();
    }

    fn current_sort(&self) -> GalleryOrder {
        self.window
            .upgrade()
            .map_or(GalleryOrder::NewestFirst, |w| {
                self.state(&w).get_sort_order()
            })
    }

    /// Put the current page on screen and start any thumbnails it is missing.
    fn show_page(&self) {
        let size = self.requested_page_size();
        self.page_size.set(size);
        let total = self.filtered.borrow().len();
        let page = gallery::clamp_page(self.page.get(), total, size);
        self.page.set(page);

        let visible: Vec<Item> =
            self.filtered.borrow()[gallery::page_range(page, total, size)].to_vec();
        let missing = self.keep_thumbs_for(&visible);
        *self.visible.borrow_mut() = visible;
        self.model.set_vec(
            self.visible
                .borrow()
                .iter()
                .map(|i| self.row_for(i))
                .collect::<Vec<_>>(),
        );

        self.update_paging_state(page, total, size);
        self.sync_selection();
        self.spawn_thumbnails(missing);
    }

    /// Drop thumbnails of other pages; return the jobs for those this page lacks.
    fn keep_thumbs_for(&self, visible: &[Item]) -> Vec<(String, PathBuf)> {
        let mut thumbs = self.thumbs.borrow_mut();
        thumbs.retain(|file, _| visible.iter().any(|i| &i.file == file));
        visible
            .iter()
            .filter(|i| !thumbs.contains_key(&i.file))
            .map(|i| (i.file.clone(), i.path.clone()))
            .collect()
    }

    fn update_paging_state(&self, page: usize, total: usize, size: usize) {
        let range = gallery::page_range(page, total, size);
        let favorites = self.items.borrow().iter().filter(|i| i.favorite()).count();
        let summary = if total == 0 {
            tr!("No wallpapers").to_owned()
        } else {
            tr!(
                "{first}–{last} of {total}  ·  {favorites} favorites",
                first = range.start + 1,
                last = range.end,
                total = total,
                favorites = favorites
            )
            .into_owned()
        };
        self.with_state(|state| {
            state.set_page_number(page as i32 + 1);
            state.set_page_count(gallery::page_count(total, size) as i32);
            state.set_summary(summary.into());
        });
    }

    // ─── Selection and the preview ──────────────────────────────────────────

    fn index_in_filtered(&self, file: &str) -> Option<usize> {
        self.filtered.borrow().iter().position(|i| i.file == file)
    }

    fn index_on_page(&self) -> Option<usize> {
        let selected = self.selected_file.borrow();
        let file = selected.as_deref()?;
        self.visible.borrow().iter().position(|i| i.file == file)
    }

    fn current_rc(&self) -> Option<Rc<Gallery>> {
        GALLERY.with(|cell| cell.borrow().as_ref().cloned())
    }

    /// Make the screen agree with `selected_file` after the page changed.
    fn sync_selection(&self) {
        let index = self.index_on_page();
        if index.is_none() && !self.previewing.get() {
            *self.selected_file.borrow_mut() = None;
        }
        let page_idx = index.map_or(-1, |i| i as i32);
        let gallery_item = index.map(|i| self.row_for(&self.visible.borrow()[i]));
        let show = self.previewing.get();
        if let (Some(window), Some(g)) = (self.window.upgrade(), self.current_rc()) {
            self.preview_host
                .sync(&window, &g, page_idx, gallery_item, show);
        }
        if show {
            self.sync_preview();
        }
    }

    fn item_at(&self, index: i32) -> Option<Item> {
        usize::try_from(index)
            .ok()
            .and_then(|i| self.visible.borrow().get(i).cloned())
    }

    fn open_preview(&self, index: i32) {
        let gallery_item = self.item_at(index).map(|i| self.row_for(&i));
        *self.selected_file.borrow_mut() = self.item_at(index).map(|i| i.file);
        self.previewing.set(true);
        if let (Some(window), Some(g)) = (self.window.upgrade(), self.current_rc()) {
            self.preview_host
                .sync(&window, &g, index, gallery_item, true);
        }
        self.sync_preview();
    }

    fn close_preview(&self) {
        self.previewing.set(false);
        *self.preview.borrow_mut() = None;
        self.preview_host.with_window(|p| {
            p.set_has_preview(false);
            p.set_preview_image(Image::default());
        });
        self.preview_host.hide();
        self.with_state(|state| {
            state.set_previewing(false);
            state.set_has_preview(false);
        });
    }

    /// Show the selected picture's details, and its large image once it is ready.
    fn sync_preview(&self) {
        let selected = self.selected_file.borrow().clone();
        let found = selected
            .as_deref()
            .and_then(|file| Some((file, self.index_in_filtered(file)?)));
        let Some((file, position)) = found else {
            self.close_preview();
            return;
        };
        let item = self.filtered.borrow()[position].clone();
        let lines: Vec<DetailLine> = gallery::detail_lines(&item)
            .into_iter()
            .map(|(label, value)| DetailLine {
                label: label.into(),
                value: value.into(),
            })
            .collect();
        let count = self.filtered.borrow().len();
        let ready = self
            .preview
            .borrow()
            .as_ref()
            .filter(|(f, _)| f == file)
            .map(|(_, image)| image.clone());
        let lines_model = ModelRc::new(VecModel::from(lines));
        let pos_text: SharedString = tr!(
            "{position} of {count}",
            position = position + 1,
            count = count
        )
        .into_owned()
        .into();
        let has_prev = position > 0;
        let has_next = position + 1 < count;
        let has_prev_img = ready.is_some();
        let prev_img = ready.clone().unwrap_or_default();

        self.preview_host.with_window(|p| {
            p.set_detail_lines(lines_model.clone());
            p.set_preview_position(pos_text.clone());
            p.set_has_previous(has_prev);
            p.set_has_next(has_next);
            p.set_has_preview(has_prev_img);
            p.set_preview_image(prev_img.clone());
        });

        self.with_state(|state| {
            state.set_detail_lines(lines_model);
            state.set_preview_position(pos_text);
            state.set_has_previous(has_prev);
            state.set_has_next(has_next);
            state.set_has_preview(has_prev_img);
            state.set_preview_image(prev_img);
        });

        if ready.is_none() {
            self.spawn_preview(item);
        }
    }

    /// Previous or next picture in the filtered list, changing page if needed.
    fn step_preview(&self, delta: i32) {
        let Some(position) = self
            .selected_file
            .borrow()
            .as_deref()
            .and_then(|f| self.index_in_filtered(f))
        else {
            return;
        };
        let Some(next) = position.checked_add_signed(delta as isize) else {
            return;
        };
        let Some(file) = self.filtered.borrow().get(next).map(|i| i.file.clone()) else {
            return;
        };

        *self.selected_file.borrow_mut() = Some(file);
        *self.preview.borrow_mut() = None;

        let target_page = next / self.page_size.get();
        if target_page != self.page.get() {
            self.page.set(target_page);
            self.show_page();
        } else {
            self.sync_selection();
            self.sync_preview();
        }
    }

    // ─── Paging ─────────────────────────────────────────────────────────────

    fn go_to_page(&self, number: i32) {
        self.page.set(usize::try_from(number - 1).unwrap_or(0));
        self.show_page();
    }

    fn step_page(&self, delta: i32) {
        let page = self.page.get().saturating_add_signed(delta as isize);
        self.page.set(page);
        self.show_page();
    }

    /// Keep what was at the top of the page in view when the page size changes.
    fn page_size_changed(&self) {
        let first = self.page.get() * self.page_size.get();
        self.page.set(first / self.requested_page_size());
        self.show_page();
    }

    // ─── Thumbnails and previews, made off the UI thread ────────────────────

    fn spawn_thumbnails(&self, jobs: Vec<(String, PathBuf)>) {
        let cache = thumbs::cache_dir();
        let workers = THUMB_WORKERS.min(jobs.len());
        for worker in 0..workers {
            let mine: Vec<(String, PathBuf)> =
                jobs.iter().skip(worker).step_by(workers).cloned().collect();
            let cache = cache.clone();
            std::thread::spawn(move || {
                for (file, path) in mine {
                    let Ok(thumb) = thumbs::load(&path, cache.as_deref(), Kind::Thumb) else {
                        continue;
                    };
                    let buffer = buffer_from(&thumb);
                    let _ = slint::invoke_from_event_loop(move || thumb_ready(file, buffer));
                }
            });
        }
    }

    fn spawn_preview(&self, item: Item) {
        let cache = thumbs::cache_dir();
        std::thread::spawn(move || {
            let Ok(preview) = thumbs::load(&item.path, cache.as_deref(), Kind::Preview) else {
                return;
            };
            let buffer = buffer_from(&preview);
            let _ = slint::invoke_from_event_loop(move || preview_ready(item.file, buffer));
        });
    }

    /// Show a thumbnail as soon as it exists, if its page is still the one on screen.
    fn accept_thumb(&self, file: String, image: Image) {
        let Some(row) = self.visible.borrow().iter().position(|i| i.file == file) else {
            return;
        };
        self.thumbs.borrow_mut().insert(file, image);
        let item = self.visible.borrow()[row].clone();
        self.model.set_row_data(row, self.row_for(&item));
    }

    fn accept_preview(&self, file: String, image: Image) {
        if self.selected_file.borrow().as_deref() != Some(file.as_str()) {
            return; // the picture changed while this was loading
        }
        *self.preview.borrow_mut() = Some((file, image.clone()));
        self.preview_host.with_window(|p| {
            p.set_preview_image(image.clone());
            p.set_has_preview(true);
        });
        self.with_state(|state| {
            state.set_preview_image(image);
            state.set_has_preview(true);
        });
    }

    // ─── Actions ────────────────────────────────────────────────────────────

    fn toggle_favorite(&self, index: i32) {
        let Some(item) = self.item_at(index) else {
            return;
        };
        let Some(entry) = item.entry.clone() else {
            return;
        };
        let favorite = !entry.favorite;

        // With a separate favorites folder the file moves along with the flag.
        let dirs = self.saver.directories();
        let mut new_path = None;
        if let Some(favorites_dir) = active_favorites_dir(&dirs) {
            let target_dir = if favorite {
                favorites_dir
            } else {
                PathBuf::from(dirs.download_dir.trim())
            };
            let target = target_dir.join(&item.file);
            if target != item.path {
                if !folder_is_reachable(&target_dir) {
                    self.say(
                        tr!(
                            "{folder} can't be reached. Is the drive connected?",
                            folder = target_dir.display()
                        )
                        .into_owned(),
                    );
                    return;
                }
                if let Err(e) = files::move_file(&item.path, &target) {
                    self.say(
                        tr!(
                            "Could not move {title} to {folder}: {error}",
                            title = item.title(),
                            folder = target_dir.display(),
                            error = e
                        )
                        .into_owned(),
                    );
                    return;
                }
                new_path = Some(target);
            }
        }

        self.save_library(|library| {
            library.set_favorite(entry.wallpaper.provider, &entry.wallpaper.id, favorite)
        });

        if let Some(stored) = self
            .items
            .borrow_mut()
            .iter_mut()
            .find(|i| i.file == entry.file)
        {
            if let Some(e) = stored.entry.as_mut() {
                e.favorite = favorite;
            }
            if let Some(path) = new_path {
                stored.path = path;
            }
        }
        self.recompute();
    }

    fn save_library(&self, change: impl FnOnce(&mut Library)) {
        let mut library = self.library.lock().unwrap();
        change(&mut library);
        if let Err(e) = library.save() {
            eprintln!("Gallery: could not save the library: {e}");
        }
    }

    fn set_wallpaper(&self, index: i32, primary_only: bool) {
        let Some(item) = self.item_at(index) else {
            return;
        };
        let Some(path) = item.path.to_str() else {
            self.say(tr!("That file's path can't be used."));
            return;
        };
        match self.changer.set_image(path, primary_only) {
            Ok(()) => {
                let message = if primary_only {
                    tr!("Set {title} on the primary screen.", title = item.title())
                } else {
                    tr!("Set {title} on all screens.", title = item.title())
                };
                self.say(message.into_owned());
            }
            Err(e) => self.say(tr!("Could not set the wallpaper: {error}", error = e).into_owned()),
        }
    }

    /// Delete the file and its cached images. If the app downloaded it, also
    /// make sure it never comes back.
    fn delete(&self, index: i32) {
        let Some(item) = self.item_at(index) else {
            return;
        };
        let position = self.index_in_filtered(&item.file);
        if let Some(cache) = thumbs::cache_dir() {
            thumbs::remove_cached(&item.path, &cache);
        }
        if let Err(e) = fs::remove_file(&item.path) {
            self.say(
                tr!(
                    "Could not delete {file}: {error}",
                    file = item.file,
                    error = e
                )
                .into_owned(),
            );
            return;
        }
        if let Some(entry) = &item.entry {
            self.save_library(|library| {
                library.block(entry.wallpaper.provider, &entry.wallpaper.id)
            });
        }

        let was_previewing = self.previewing.get();
        if was_previewing {
            // Avoid sync_preview() closing early during recompute() while we pick the neighbour.
            self.previewing.set(false);
        }

        self.items.borrow_mut().retain(|i| i.file != item.file);
        *self.selected_file.borrow_mut() = None;
        self.rebuild_sources();
        self.recompute();

        if was_previewing {
            self.preview_neighbour_of(position);
        }
        self.say(tr!("Deleted {title}.", title = item.title()).into_owned());
    }

    /// After deleting in the preview, show the picture that took its place (or the one before).
    fn preview_neighbour_of(&self, position: Option<usize>) {
        let next = position.and_then(|p| {
            let filtered = self.filtered.borrow();
            filtered
                .get(p)
                .or_else(|| p.checked_sub(1).and_then(|q| filtered.get(q)))
                .map(|i| i.file.clone())
        });
        match next {
            Some(file) => {
                *self.selected_file.borrow_mut() = Some(file.clone());
                *self.preview.borrow_mut() = None;
                self.previewing.set(true);
                if let Some(at) = self.index_in_filtered(&file) {
                    self.page.set(at / self.page_size.get());
                }
                self.show_page();
            }
            None => self.close_preview(),
        }
    }

    fn open_link(&self, index: i32, link: impl Fn(&Item) -> Option<String>) {
        let Some(url) = self.item_at(index).and_then(|item| link(&item)) else {
            return;
        };
        if let Err(e) = open::that(&url) {
            self.say(tr!("Could not open {target}: {error}", target = url, error = e).into_owned());
        }
    }

    fn open_folder(&self) {
        let dir = self.download_dir();
        if let Err(e) = open::that(&dir) {
            self.say(
                tr!(
                    "Could not open {target}: {error}",
                    target = dir.display(),
                    error = e
                )
                .into_owned(),
            );
        }
    }
}
