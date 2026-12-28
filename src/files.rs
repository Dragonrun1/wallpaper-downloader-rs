// src/files.rs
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

//! Where the app keeps its files, and how they are read and written.
//!
//! Everything that lives on disk goes through here, so the folders, the
//! crash-safe writing and the "missing or broken file" handling are the same
//! everywhere: the config, the changer state, the schedule log, the library
//! and the downloaded images.

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, OnceLock},
    thread::{self, JoinHandle},
};

use directories::ProjectDirs;
use serde::{Serialize, de::DeserializeOwned};

/// The name of the app's folders. Changing it would orphan everyone's files.
const APP: &str = "wallpaper-downloader-rs";

/// The ending of a file that is still being written.
const PART: &str = "part";

/// The folders the OS sets aside for an app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Settings the person chose.
    Config,
    /// What the app remembers: state, the library, the schedule log.
    Data,
    /// Things that can be rebuilt, like thumbnails.
    Cache,
}

impl Place {
    /// `None` if the OS can't say where, e.g. there is no home folder.
    pub fn dir(self) -> Option<PathBuf> {
        let dirs = ProjectDirs::from("", "", APP)?;
        Some(
            match self {
                Self::Config => dirs.config_dir(),
                Self::Data => dirs.data_dir(),
                Self::Cache => dirs.cache_dir(),
            }
            .to_path_buf(),
        )
    }
}

/// A named file in one of the app's folders, saved as TOML or JSON.
#[derive(Debug, Clone, Copy)]
pub struct AppFile {
    place: Place,
    name: &'static str,
}

impl AppFile {
    pub const fn config(name: &'static str) -> Self {
        Self {
            place: Place::Config,
            name,
        }
    }

    pub const fn data(name: &'static str) -> Self {
        Self {
            place: Place::Data,
            name,
        }
    }

    pub fn path(&self) -> Option<PathBuf> {
        self.place.dir().map(|dir| dir.join(self.name))
    }

    fn require_path(&self) -> io::Result<PathBuf> {
        self.path().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("no folder for {}", self.name),
            )
        })
    }

    /// Never fails: a missing, unreadable or invalid file gives the default.
    pub fn load_toml_or_default<T: DeserializeOwned + Default>(&self) -> T {
        self.path()
            .map(|path| load_toml_or_default(&path))
            .unwrap_or_default()
    }

    pub fn save_toml<T: Serialize>(&self, value: &T) -> io::Result<()> {
        save_toml(&self.require_path()?, value)
    }

    /// Changes some keys of the file and leaves the rest alone. See `update_toml`.
    pub fn update_toml(&self, change: impl FnOnce(&mut toml::Table)) -> io::Result<()> {
        update_toml(&self.require_path()?, change)
    }

    /// Like `save_toml`, but the writing happens in the background. See `save_toml_later`.
    pub fn save_toml_later<T: Serialize>(&self, value: &T) -> io::Result<()> {
        save_toml_later(&self.require_path()?, value)
    }

    /// Like `save_toml_later`, as JSON.
    pub fn save_json_later<T: Serialize>(&self, value: &T) -> io::Result<()> {
        save_json_later(&self.require_path()?, value)
    }
}

/// `config.toml` and `"bak"` give `config.toml.bak`.
pub fn appended(path: &Path, ext: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".");
    name.push(ext);
    PathBuf::from(name)
}

/// `Ok(None)` if the file doesn't exist.
pub fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// `Ok(None)` if the file doesn't exist.
pub fn read_text(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Writes to `<path>.part` first and then renames it, so a crash can't leave
/// a half-written file behind. Makes the folder if needed.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let part = appended(path, PART);
    fs::write(&part, bytes)?;
    fs::rename(&part, path).inspect_err(|_| {
        let _ = fs::remove_file(&part);
    })
}

/// `write_atomic` for code that is already async (the downloads).
pub async fn write_atomic_async(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let part = appended(path, PART);
    tokio::fs::write(&part, bytes).await?;
    if let Err(e) = tokio::fs::rename(&part, path).await {
        let _ = tokio::fs::remove_file(&part).await;
        return Err(e);
    }
    Ok(())
}

/// Moves a file, even to another drive (where a plain rename can't). Makes the
/// destination folder if needed and refuses to replace an existing file.
pub fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    if to.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("{} already exists", to.display()),
        ));
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    // Another drive: copy beside the destination first, so a half-copied file never has its final name.
    let part = appended(to, PART);
    let finish = fs::copy(from, &part).and_then(|_| fs::rename(&part, to));
    if let Err(e) = finish {
        let _ = fs::remove_file(&part);
        return Err(e);
    }
    fs::remove_file(from)
}

fn toml_bytes<T: Serialize>(value: &T) -> io::Result<Vec<u8>> {
    toml::to_string_pretty(value)
        .map(String::into_bytes)
        .map_err(io::Error::other)
}

fn json_bytes<T: Serialize>(value: &T) -> io::Result<Vec<u8>> {
    serde_json::to_vec_pretty(value).map_err(io::Error::other)
}

pub fn save_toml<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    write_atomic(path, &toml_bytes(value)?)
}

/// Changes some of the keys in a TOML file and leaves the rest alone, so that
/// several parts of the app can share one file. `change` is given the file's
/// current contents, which are empty if it is missing or invalid.
pub fn update_toml(path: &Path, change: impl FnOnce(&mut toml::Table)) -> io::Result<()> {
    let mut table = match read_text(path)? {
        Some(text) => toml::from_str(&text).unwrap_or_else(|e| {
            eprintln!("Replacing invalid file {}: {e}", path.display());
            toml::Table::new()
        }),
        None => toml::Table::new(),
    };
    change(&mut table);
    save_toml(path, &table)
}

/// Turns `value` into TOML now and has it written in the background, so the
/// caller never waits for the disk (or holds a lock while the disk is busy).
/// Only a problem with `value` itself is returned; a failed write is reported
/// on stderr. Call `flush_all` before the app exits.
pub fn save_toml_later<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    writer_for(path).put(toml_bytes(value)?);
    Ok(())
}

/// `save_toml_later`, as JSON.
pub fn save_json_later<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    writer_for(path).put(json_bytes(value)?);
    Ok(())
}

/// Waits until everything handed to `save_*_later` has reached the disk.
pub fn flush_all() {
    let writers: Vec<_> = writers().lock().unwrap().values().cloned().collect();
    for writer in writers {
        writer.flush();
    }
}

fn writers() -> &'static Mutex<HashMap<PathBuf, Arc<WriteBehind>>> {
    static WRITERS: OnceLock<Mutex<HashMap<PathBuf, Arc<WriteBehind>>>> = OnceLock::new();
    WRITERS.get_or_init(Mutex::default)
}

/// One background writer per file, so writes to a file never overlap.
fn writer_for(path: &Path) -> Arc<WriteBehind> {
    let mut writers = writers().lock().unwrap();
    writers
        .entry(path.to_path_buf())
        .or_insert_with(|| Arc::new(WriteBehind::new(path.to_path_buf())))
        .clone()
}

/// Writes one file on a background thread. `put` hands over the newest
/// contents and returns at once. If more arrive while a file write is underway,
/// only the latest of them is written next, so a burst of saves costs a write
/// or two and an old snapshot can never land after a newer one.
struct WriteBehind {
    path: PathBuf,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<Pending>,
    changed: Condvar,
}

#[derive(Default)]
struct Pending {
    next: Option<Vec<u8>>,
    writing: bool,
    closed: bool,
}

impl WriteBehind {
    fn new(path: PathBuf) -> Self {
        let shared = Arc::new(Shared::default());
        let thread = {
            let (shared, path) = (shared.clone(), path.clone());
            thread::Builder::new()
                .name("file-writer".into())
                .spawn(move || write_loop(&shared, &path))
                .ok()
        };
        Self {
            path,
            shared,
            thread,
        }
    }

    fn put(&self, bytes: Vec<u8>) {
        if self.thread.is_none() {
            // No thread to be had: write here rather than lose the data.
            report(&self.path, write_atomic(&self.path, &bytes));
            return;
        }
        self.shared.state.lock().unwrap().next = Some(bytes);
        self.shared.changed.notify_all();
    }

    /// Wait until everything handed over so far has been written.
    fn flush(&self) {
        let mut state = self.shared.state.lock().unwrap();
        while state.next.is_some() || state.writing {
            state = self.shared.changed.wait(state).unwrap();
        }
    }
}

impl Drop for WriteBehind {
    fn drop(&mut self) {
        self.shared.state.lock().unwrap().closed = true;
        self.shared.changed.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join(); // writes what is still waiting first
        }
    }
}

fn write_loop(shared: &Shared, path: &Path) {
    let mut state = shared.state.lock().unwrap();
    loop {
        if let Some(bytes) = state.next.take() {
            state.writing = true;
            drop(state);
            report(path, write_atomic(path, &bytes));
            state = shared.state.lock().unwrap();
            state.writing = false;
            shared.changed.notify_all();
        } else if state.closed {
            return;
        } else {
            state = shared.changed.wait(state).unwrap();
        }
    }
}

fn report(path: &Path, result: io::Result<()>) {
    if let Err(e) = result {
        eprintln!("Could not save {}: {e}", path.display());
    }
}

/// Never fails. A missing file is normal; an unreadable or invalid one is
/// reported on stderr. Either way the default is used.
pub fn load_toml_or_default<T: DeserializeOwned + Default>(path: &Path) -> T {
    match read_text(path) {
        Ok(Some(text)) => toml::from_str(&text).unwrap_or_else(|e| {
            eprintln!("Ignoring invalid file {}: {e}", path.display());
            T::default()
        }),
        Ok(None) => T::default(),
        Err(e) => {
            eprintln!("Could not read {}: {e}", path.display());
            T::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    #[serde(default)]
    struct Sample {
        count: u32,
        name: String,
    }

    fn fresh(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wd-files-{name}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_suffix_is_added_to_the_whole_name() {
        assert_eq!(
            appended(Path::new("a/config.toml"), "bak"),
            Path::new("a/config.toml.bak")
        );
        assert_eq!(appended(Path::new("x"), "part"), Path::new("x.part"));
    }

    #[test]
    fn writing_makes_folders_replaces_the_old_file_and_leaves_no_part_file() {
        let dir = fresh("write");
        let file = dir.join("deep").join("er").join("f.txt");
        write_atomic(&file, b"one").unwrap();
        write_atomic(&file, b"two").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"two");
        assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn a_failed_write_cleans_up_after_itself() {
        let dir = fresh("fail");
        let target = dir.join("taken");
        fs::create_dir(&target).unwrap(); // a file can't replace a folder
        assert!(write_atomic(&target, b"x").is_err());
        assert!(!appended(&target, PART).exists());
    }

    #[tokio::test]
    async fn the_async_write_behaves_the_same() {
        let dir = fresh("async");
        let file = dir.join("sub").join("img.jpg");
        write_atomic_async(&file, b"pixels").await.unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"pixels");
        assert!(!appended(&file, PART).exists());

        let taken = dir.join("taken");
        fs::create_dir(&taken).unwrap();
        assert!(write_atomic_async(&taken, b"x").await.is_err());
        assert!(!appended(&taken, PART).exists());
    }

    #[test]
    fn a_file_can_be_moved_into_a_new_folder() {
        let dir = fresh("move");
        let from = dir.join("a.jpg");
        fs::write(&from, b"pixels").unwrap();
        let to = dir.join("favorites").join("a.jpg");
        move_file(&from, &to).unwrap();
        assert!(!from.exists());
        assert_eq!(fs::read(&to).unwrap(), b"pixels");
        assert!(!appended(&to, PART).exists());
    }

    #[test]
    fn moving_never_replaces_a_file_that_is_already_there() {
        let dir = fresh("move-exists");
        let (from, to) = (dir.join("a.jpg"), dir.join("b.jpg"));
        fs::write(&from, b"new").unwrap();
        fs::write(&to, b"old").unwrap();
        assert_eq!(
            move_file(&from, &to).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&from).unwrap(), b"new");
        assert_eq!(fs::read(&to).unwrap(), b"old");
    }

    #[test]
    fn moving_a_missing_file_fails_and_leaves_nothing_behind() {
        let dir = fresh("move-missing");
        let to = dir.join("sub").join("a.jpg");
        assert!(move_file(&dir.join("nope.jpg"), &to).is_err());
        assert!(!to.exists());
        assert!(!appended(&to, PART).exists());
    }

    #[test]
    fn a_missing_file_is_none_not_an_error() {
        let dir = fresh("read");
        assert!(read(&dir.join("nope")).unwrap().is_none());
        assert!(read_text(&dir.join("nope")).unwrap().is_none());
        fs::write(dir.join("yes"), "hi").unwrap();
        assert_eq!(read_text(&dir.join("yes")).unwrap().as_deref(), Some("hi"));
    }

    #[test]
    fn toml_files_load_save_and_fall_back_to_the_default() {
        let dir = fresh("toml");
        let file = dir.join("s.toml");
        assert_eq!(
            load_toml_or_default::<Sample>(&file),
            Sample::default(),
            "missing"
        );

        let saved = Sample {
            count: 3,
            name: "x".into(),
        };
        save_toml(&file, &saved).unwrap();
        assert_eq!(load_toml_or_default::<Sample>(&file), saved);

        fs::write(&file, "count = \"many\"").unwrap();
        assert_eq!(
            load_toml_or_default::<Sample>(&file),
            Sample::default(),
            "invalid"
        );
    }

    #[test]
    fn updating_a_toml_file_changes_only_the_keys_asked_for() {
        let dir = fresh("update");
        let file = dir.join("s.toml");
        fs::write(&file, "keep = 1\nchange = 1\n\n[table]\nx = 1\n").unwrap();

        update_toml(&file, |t| {
            t.insert("change".into(), toml::Value::Integer(2));
            t.insert("new".into(), toml::Value::Boolean(true));
        })
        .unwrap();

        let back: toml::Table = toml::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(
            back,
            "keep = 1\nchange = 2\nnew = true\n[table]\nx = 1\n"
                .parse::<toml::Table>()
                .unwrap()
        );
    }

    #[test]
    fn updating_makes_a_missing_or_invalid_file() {
        let dir = fresh("update-new");
        let file = dir.join("deeper").join("s.toml");
        update_toml(&file, |t| {
            t.insert("a".into(), toml::Value::Integer(1));
        })
        .unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap().trim(), "a = 1");

        fs::write(&file, "this is [not toml").unwrap();
        update_toml(&file, |t| {
            t.insert("b".into(), toml::Value::Integer(2));
        })
        .unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap().trim(), "b = 2");
    }

    #[test]
    fn json_files_are_written_in_the_background_the_same_way() {
        let dir = fresh("json");
        let file = dir.join("s.json");
        save_json_later(
            &file,
            &Sample {
                count: 1,
                name: "y".into(),
            },
        )
        .unwrap();
        flush_all();
        let back: Sample = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(
            back,
            Sample {
                count: 1,
                name: "y".into()
            }
        );
    }

    #[test]
    fn toml_saved_later_is_there_after_a_flush() {
        let dir = fresh("later");
        let file = dir.join("s.toml");
        save_toml_later(
            &file,
            &Sample {
                count: 4,
                name: "z".into(),
            },
        )
        .unwrap();
        flush_all();
        assert_eq!(
            load_toml_or_default::<Sample>(&file),
            Sample {
                count: 4,
                name: "z".into()
            }
        );
    }

    #[test]
    fn a_burst_of_saves_ends_with_the_newest_and_dropping_waits_for_the_write() {
        let dir = fresh("burst");
        let file = dir.join("f.txt");
        let writer = WriteBehind::new(file.clone());
        for i in 0..200 {
            writer.put(format!("version {i}").into_bytes());
        }
        drop(writer);
        assert_eq!(fs::read_to_string(&file).unwrap(), "version 199");
        assert!(!appended(&file, PART).exists());
    }

    #[test]
    fn flush_waits_until_the_contents_are_on_disk() {
        let dir = fresh("flush");
        let file = dir.join("f.txt");
        let writer = WriteBehind::new(file.clone());
        writer.put(b"hello".to_vec());
        writer.flush();
        assert_eq!(fs::read(&file).unwrap(), b"hello");
    }

    #[test]
    fn a_failed_write_does_not_stop_the_next_one() {
        let dir = fresh("recover");
        let blocker = dir.join("blocker");
        fs::write(&blocker, b"a file where a folder is needed").unwrap();
        let file = blocker.join("f.txt");

        let writer = WriteBehind::new(file.clone());
        writer.put(b"lost".to_vec());
        writer.flush(); // fails, and says so on stderr

        fs::remove_file(&blocker).unwrap();
        writer.put(b"kept".to_vec());
        writer.flush();
        assert_eq!(fs::read(&file).unwrap(), b"kept");
    }
}
