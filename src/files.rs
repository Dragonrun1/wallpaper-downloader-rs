//! Where the app keeps its files, and how they are read and written.
//!
//! Everything that lives on disk goes through here, so the folders, the
//! crash-safe writing and the "missing or broken file" handling are the same
//! everywhere: the config, the changer state, the schedule log, the library
//! and the downloaded images.

use std::{
    fs, io,
    path::{Path, PathBuf},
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
        Self { place: Place::Config, name }
    }

    pub const fn data(name: &'static str) -> Self {
        Self { place: Place::Data, name }
    }

    pub fn path(&self) -> Option<PathBuf> {
        self.place.dir().map(|dir| dir.join(self.name))
    }

    fn require_path(&self) -> io::Result<PathBuf> {
        self.path()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("no folder for {}", self.name)))
    }

    /// Never fails: a missing, unreadable or invalid file gives the default.
    pub fn load_toml_or_default<T: DeserializeOwned + Default>(&self) -> T {
        self.path().map(|path| load_toml_or_default(&path)).unwrap_or_default()
    }

    pub fn save_toml<T: Serialize>(&self, value: &T) -> io::Result<()> {
        save_toml(&self.require_path()?, value)
    }

    pub fn save_json<T: Serialize>(&self, value: &T) -> io::Result<()> {
        save_json(&self.require_path()?, value)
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

pub fn save_toml<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let text = toml::to_string_pretty(value).map_err(io::Error::other)?;
    write_atomic(path, text.as_bytes())
}

pub fn save_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    write_atomic(path, &bytes)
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
        assert_eq!(appended(Path::new("a/config.toml"), "bak"), Path::new("a/config.toml.bak"));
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
        assert_eq!(move_file(&from, &to).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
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
        assert_eq!(load_toml_or_default::<Sample>(&file), Sample::default(), "missing");

        let saved = Sample { count: 3, name: "x".into() };
        save_toml(&file, &saved).unwrap();
        assert_eq!(load_toml_or_default::<Sample>(&file), saved);

        fs::write(&file, "count = \"many\"").unwrap();
        assert_eq!(load_toml_or_default::<Sample>(&file), Sample::default(), "invalid");
    }

    #[test]
    fn json_files_are_written_the_same_way() {
        let dir = fresh("json");
        let file = dir.join("s.json");
        save_json(&file, &Sample { count: 1, name: "y".into() }).unwrap();
        let back: Sample = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        assert_eq!(back, Sample { count: 1, name: "y".into() });
    }
}
