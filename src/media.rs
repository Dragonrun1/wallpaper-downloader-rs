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
