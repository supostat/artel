use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use artel_proto::ResponseError;

pub struct ProjectRepository {
    root: PathBuf,
    root_as_text: String,
}

impl ProjectRepository {
    pub fn at(path: &Path) -> Result<Self, ResponseError> {
        if !path.is_absolute() {
            return Err(ResponseError::refused(format!(
                "project path {} is not absolute",
                path.display()
            )));
        }
        let top_level = Command::new("git")
            .arg("-C")
            .arg(path)
            .args(["rev-parse", "--show-toplevel"])
            .output()
            .map_err(|source| {
                ResponseError::internal_error(format!("git could not be started: {source}"))
            })?;
        if !top_level.status.success() {
            return Err(ResponseError::refused(format!(
                "{} is not the working tree of a git repository",
                path.display()
            )));
        }
        let top_level = PathBuf::from(String::from_utf8_lossy(&top_level.stdout).trim_end());
        let root = without_links(path)?;
        if root != without_links(&top_level)? {
            return Err(ResponseError::refused(format!(
                "{} lies inside the repository {}: register the root of the repository",
                path.display(),
                top_level.display()
            )));
        }
        let Some(root_as_text) = root.to_str().map(str::to_owned) else {
            return Err(ResponseError::refused(format!(
                "project path {} is not UTF-8, the shared config cannot hold it",
                root.display()
            )));
        };
        Ok(Self { root, root_as_text })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn root_as_text(&self) -> &str {
        &self.root_as_text
    }

    pub fn is_at(&self, path: &Path) -> bool {
        fs::canonicalize(path).is_ok_and(|path_without_links| path_without_links == self.root)
    }
}

fn without_links(path: &Path) -> Result<PathBuf, ResponseError> {
    fs::canonicalize(path)
        .map_err(|source| ResponseError::internal_error(format!("{}: {source}", path.display())))
}
