use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
pub(super) fn composed(path: &Path) -> PathBuf {
    use unicode_normalization::UnicodeNormalization;

    match path.to_str() {
        Some(text) => text.nfc().collect::<String>().into(),
        None => path.to_owned(),
    }
}

#[cfg(not(target_os = "macos"))]
pub(super) fn composed(path: &Path) -> PathBuf {
    path.to_owned()
}
