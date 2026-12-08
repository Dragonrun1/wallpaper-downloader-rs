// src/wallpapers/thumbs.rs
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

//! Small preview images for the gallery, cached on disk so a picture is only
//! decoded once. Two sizes: a thumbnail for the grid and a larger preview.

use std::{
    collections::HashSet,
    fs,
    io::BufWriter,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use crate::files::Place;
use anyhow::{Context, Result};
use image::codecs::jpeg::JpegEncoder;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// For the grid: small, kept as PNG.
    Thumb,
    /// For looking at one picture: bigger, kept as JPEG.
    Preview,
}

impl Kind {
    /// Pictures fit inside this box, keeping their proportions.
    fn bounds(self) -> (u32, u32) {
        match self {
            Self::Thumb => (320, 200),
            Self::Preview => (1280, 800),
        }
    }

    fn suffix(self) -> &'static str {
        match self {
            Self::Thumb => "t.png",
            Self::Preview => "p.jpg",
        }
    }
}

pub struct Thumb {
    pub width: u32,
    pub height: u32,
    /// RGBA, row by row.
    pub rgba: Vec<u8>,
}

pub fn cache_dir() -> Option<PathBuf> {
    Place::Cache.dir().map(|dir| dir.join("thumbnails"))
}

/// A stable 64-bit hash (FNV-1a); `DefaultHasher` may change between Rust versions.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, b| {
        (hash ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The cache file's name for this picture. It covers the path, the size and
/// the modification time, so an edited or replaced file gets a fresh one.
pub fn cache_name(path: &Path, kind: Kind) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    let modified = meta
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs();
    let key = format!("{}|{}|{modified}", path.to_string_lossy(), meta.len());
    Some(format!("{:016x}-{}", fnv1a(key.as_bytes()), kind.suffix()))
}

fn to_thumb(image: &image::DynamicImage) -> Thumb {
    let rgba = image.to_rgba8();
    Thumb {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    }
}

fn save(image: &image::DynamicImage, file: &Path, kind: Kind) -> Result<()> {
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    match kind {
        Kind::Thumb => image.save_with_format(file, image::ImageFormat::Png)?,
        Kind::Preview => {
            let writer = BufWriter::new(fs::File::create(file)?);
            image::DynamicImage::ImageRgb8(image.to_rgb8())
                .write_with_encoder(JpegEncoder::new_with_quality(writer, 88))?;
        }
    }
    Ok(())
}

/// The picture at `kind` size, from the cache if it is there, else made now
/// (and cached, if there is a cache).
pub fn load(path: &Path, cache: Option<&Path>, kind: Kind) -> Result<Thumb> {
    let cached = cache
        .zip(cache_name(path, kind))
        .map(|(dir, name)| dir.join(name));
    if let Some(file) = cached.as_ref().filter(|f| f.is_file()) {
        if let Ok(image) = image::open(file) {
            return Ok(to_thumb(&image));
        }
    }

    let image = image::ImageReader::open(path)
        .with_context(|| format!("could not open {}", path.display()))?
        .with_guessed_format()?
        .decode()
        .with_context(|| format!("could not read {} as an image", path.display()))?;
    let (max_w, max_h) = kind.bounds();
    let small = image.thumbnail(max_w, max_h);

    if let Some(file) = cached {
        // Best effort: a failed cache write just means doing it again next time
        let _ = save(&small, &file, kind);
    }
    Ok(to_thumb(&small))
}

/// Delete a picture's cached images. Call before deleting the picture itself,
/// because the names depend on its size and date.
pub fn remove_cached(path: &Path, cache: &Path) {
    for kind in [Kind::Thumb, Kind::Preview] {
        if let Some(name) = cache_name(path, kind) {
            let _ = fs::remove_file(cache.join(name));
        }
    }
}

/// Delete cached images that no longer belong to any of the `live` pictures
/// (deleted outside the app, replaced, or left by an older version).
/// Returns how many files were removed.
pub fn prune(cache: &Path, live: &[PathBuf]) -> usize {
    let keep: HashSet<String> = live
        .iter()
        .flat_map(|path| {
            [Kind::Thumb, Kind::Preview]
                .into_iter()
                .filter_map(|kind| cache_name(path, kind))
        })
        .collect();
    let Ok(entries) = fs::read_dir(cache) else {
        return 0;
    };

    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let ours = name.ends_with(".png") || name.ends_with(".jpg");
        if ours && !keep.contains(&name) && fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::default_wallpaper_dir;

    fn fresh(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_png(path: &Path, width: u32, height: u32) {
        image::RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 128])
        })
        .save(path)
        .unwrap();
    }

    #[test]
    fn thumbnails_keep_their_proportions_and_fit_the_box() {
        let dir = fresh("wd-thumbs-fit");
        write_png(&dir.join("wide.png"), 1600, 800);
        write_png(&dir.join("tall.png"), 400, 1200);

        let wide = load(&dir.join("wide.png"), None, Kind::Thumb).unwrap();
        assert_eq!((wide.width, wide.height), (320, 160));
        assert_eq!(wide.rgba.len(), (wide.width * wide.height * 4) as usize);

        let tall = load(&dir.join("tall.png"), None, Kind::Thumb).unwrap();
        assert!(
            tall.width <= 320 && tall.height <= 200,
            "{}x{}",
            tall.width,
            tall.height
        );
        assert_eq!(tall.height, 200);
    }

    #[test]
    fn previews_are_bigger_than_thumbnails_but_still_bounded() {
        let dir = fresh("wd-thumbs-preview");
        write_png(&dir.join("big.png"), 3000, 1500);
        let thumb = load(&dir.join("big.png"), None, Kind::Thumb).unwrap();
        let preview = load(&dir.join("big.png"), None, Kind::Preview).unwrap();
        assert_eq!((preview.width, preview.height), (1280, 640));
        assert!(preview.width > thumb.width);
    }

    #[test]
    fn both_kinds_are_cached_in_their_own_format_and_then_used() {
        let dir = fresh("wd-thumbs-cache");
        let cache = dir.join("cache");
        write_png(&dir.join("a.png"), 2000, 1000);

        load(&dir.join("a.png"), Some(&cache), Kind::Thumb).unwrap();
        load(&dir.join("a.png"), Some(&cache), Kind::Preview).unwrap();
        let thumb_file = cache.join(cache_name(&dir.join("a.png"), Kind::Thumb).unwrap());
        let preview_file = cache.join(cache_name(&dir.join("a.png"), Kind::Preview).unwrap());
        assert!(thumb_file.is_file() && preview_file.is_file());
        assert!(thumb_file.to_string_lossy().ends_with("-t.png"));
        assert!(preview_file.to_string_lossy().ends_with("-p.jpg"));
        assert_eq!(
            image::ImageReader::open(&preview_file)
                .unwrap()
                .with_guessed_format()
                .unwrap()
                .format(),
            Some(image::ImageFormat::Jpeg)
        );

        // swap the cached thumbnail for a recognisable one: the next load must return it
        write_png(&thumb_file, 10, 5);
        let again = load(&dir.join("a.png"), Some(&cache), Kind::Thumb).unwrap();
        assert_eq!((again.width, again.height), (10, 5));
    }

    #[test]
    fn a_changed_file_gets_new_cache_names() {
        let dir = fresh("wd-thumbs-changed");
        write_png(&dir.join("a.png"), 1000, 500);
        let before = cache_name(&dir.join("a.png"), Kind::Thumb).unwrap();
        write_png(&dir.join("a.png"), 1200, 600);
        assert_ne!(before, cache_name(&dir.join("a.png"), Kind::Thumb).unwrap());
        assert_ne!(
            cache_name(&dir.join("a.png"), Kind::Thumb),
            cache_name(&dir.join("a.png"), Kind::Preview)
        );
    }

    #[test]
    fn removing_a_pictures_cache_leaves_the_others() {
        let dir = fresh("wd-thumbs-remove");
        let cache = dir.join("cache");
        write_png(&dir.join("a.png"), 800, 400);
        write_png(&dir.join("b.png"), 800, 400);
        for name in ["a.png", "b.png"] {
            load(&dir.join(name), Some(&cache), Kind::Thumb).unwrap();
            load(&dir.join(name), Some(&cache), Kind::Preview).unwrap();
        }
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 4);

        remove_cached(&dir.join("a.png"), &cache);
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 2);
        assert!(
            cache
                .join(cache_name(&dir.join("b.png"), Kind::Thumb).unwrap())
                .is_file()
        );
    }

    #[test]
    fn pruning_removes_only_what_no_picture_owns() {
        let dir = fresh("wd-thumbs-prune");
        let cache = dir.join("cache");
        write_png(&dir.join("keep.png"), 800, 400);
        write_png(&dir.join("gone.png"), 800, 400);
        for name in ["keep.png", "gone.png"] {
            load(&dir.join(name), Some(&cache), Kind::Thumb).unwrap();
        }
        fs::write(
            cache.join("0123456789abcdef.png"),
            b"left by an older version",
        )
        .unwrap();
        fs::write(cache.join("notes.txt"), b"not ours to touch").unwrap();

        let removed = prune(&cache, &[dir.join("keep.png")]);
        assert_eq!(removed, 2); // gone.png's thumbnail and the old-version file
        assert!(
            cache
                .join(cache_name(&dir.join("keep.png"), Kind::Thumb).unwrap())
                .is_file()
        );
        assert!(cache.join("notes.txt").is_file());
        assert_eq!(prune(Path::new("/definitely/not/here"), &[]), 0);
    }

    #[test]
    fn things_that_are_not_images_are_errors_not_panics() {
        let dir = fresh("wd-thumbs-bad");
        fs::write(dir.join("fake.jpg"), b"just some text").unwrap();
        assert!(load(&dir.join("fake.jpg"), None, Kind::Thumb).is_err());
        assert!(load(&dir.join("missing.png"), None, Kind::Preview).is_err());
    }

    // ─── Do the pictures carry their own thumbnails? ────────────────────────
    //
    // JPEG files can hold a small preview in their EXIF data. These helpers
    // exist only to find out how many of your pictures actually have one.

    /// The JPEG thumbnail an image file carries in its EXIF data, if any.
    fn embedded_thumbnail(path: &Path) -> Option<Vec<u8>> {
        let file = fs::File::open(path).ok()?;
        let exif = exif::Reader::new()
            .read_from_container(&mut std::io::BufReader::new(file))
            .ok()?;
        let offset = exif
            .get_field(exif::Tag::JPEGInterchangeFormat, exif::In::THUMBNAIL)?
            .value
            .get_uint(0)? as usize;
        let length = exif
            .get_field(exif::Tag::JPEGInterchangeFormatLength, exif::In::THUMBNAIL)?
            .value
            .get_uint(0)? as usize;
        exif.buf().get(offset..offset + length).map(<[u8]>::to_vec)
    }

    fn jpeg_bytes(width: u32, height: u32) -> Vec<u8> {
        let image =
            image::RgbImage::from_fn(width, height, |x, y| image::Rgb([x as u8, y as u8, 99]));
        let mut out = Vec::new();
        image::DynamicImage::ImageRgb8(image)
            .write_with_encoder(JpegEncoder::new_with_quality(&mut out, 80))
            .unwrap();
        out
    }

    /// `main` with an EXIF block holding `thumb` as its thumbnail.
    fn jpeg_with_exif_thumbnail(main: &[u8], thumb: &[u8]) -> Vec<u8> {
        let description = exif::Field {
            tag: exif::Tag::ImageDescription,
            ifd_num: exif::In::PRIMARY,
            value: exif::Value::Ascii(vec![b"test".to_vec()]),
        };
        let mut writer = exif::experimental::Writer::new();
        writer.push_field(&description);
        writer.set_jpeg(thumb, exif::In::THUMBNAIL);
        let mut tiff = std::io::Cursor::new(Vec::new());
        writer.write(&mut tiff, false).unwrap();

        let mut payload = b"Exif\0\0".to_vec();
        payload.extend(tiff.into_inner());
        let mut out = vec![0xFF, 0xD8, 0xFF, 0xE1];
        out.extend(((payload.len() + 2) as u16).to_be_bytes());
        out.extend(payload);
        out.extend(&main[2..]); // everything after the start-of-image marker
        out
    }

    #[test]
    fn an_embedded_thumbnail_is_found_when_there_is_one() {
        let dir = fresh("wd-thumbs-embedded");
        let thumb = jpeg_bytes(16, 8);
        fs::write(
            dir.join("with.jpg"),
            jpeg_with_exif_thumbnail(&jpeg_bytes(64, 32), &thumb),
        )
        .unwrap();
        fs::write(dir.join("without.jpg"), jpeg_bytes(64, 32)).unwrap();
        write_png(&dir.join("plain.png"), 64, 32);

        let found = embedded_thumbnail(&dir.join("with.jpg")).expect("should find it");
        assert_eq!(found, thumb);
        let size = imagesize::blob_size(&found).unwrap();
        assert_eq!((size.width, size.height), (16, 8));

        assert!(embedded_thumbnail(&dir.join("without.jpg")).is_none());
        assert!(embedded_thumbnail(&dir.join("plain.png")).is_none());
        assert!(embedded_thumbnail(&dir.join("missing.jpg")).is_none());
    }

    /// Reads a real folder. Run it with:
    ///   cargo test survey_embedded_thumbnails -- --ignored --nocapture
    /// (add WD_DIR=/some/folder to look somewhere other than the download folder).
    #[test]
    #[ignore = "reads your wallpaper folder"]
    fn survey_embedded_thumbnails() {
        let dir = std::env::var("WD_DIR")
            .ok()
            .map(PathBuf::from)
            .or_else(|| default_wallpaper_dir())
            .expect("no folder to look in");
        println!("Looking in {}", dir.display());

        let (mut files, mut with_thumb) = (0, 0);
        let mut widths = Vec::new();
        let mut by_extension: std::collections::BTreeMap<String, (u32, u32)> = Default::default();
        for entry in fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            if !["jpg", "jpeg", "png", "webp"].contains(&ext.as_str()) {
                continue;
            }
            files += 1;
            let counts = by_extension.entry(ext).or_default();
            counts.0 += 1;
            if let Some(thumb) = embedded_thumbnail(&path) {
                with_thumb += 1;
                counts.1 += 1;
                widths.extend(imagesize::blob_size(&thumb).ok().map(|s| s.width));
            }
        }

        println!("{with_thumb} of {files} pictures carry an embedded thumbnail");
        for (ext, (all, with)) in &by_extension {
            println!("  .{ext}: {with} of {all}");
        }
        if let (Some(min), Some(max)) = (widths.iter().min(), widths.iter().max()) {
            let big = widths.iter().filter(|w| **w >= 320).count();
            println!(
                "embedded thumbnail widths: {min} to {max} pixels; {big} are at least as wide as our grid thumbnails (320)"
            );
        }
    }

    #[test]
    fn the_hash_is_stable() {
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    }
}
