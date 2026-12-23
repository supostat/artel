use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use agent_client_protocol::v1::schema::{
    PermissionOptionId, PermissionOptionKind, RequestPermissionRequest, ToolCallContent,
    ToolCallUpdateFields,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionBoundary {
    copy_directory: PathBuf,
    allowed_roots: Vec<PathBuf>,
}

impl PermissionBoundary {
    pub fn around(copy_directory: &Path, share_targets: &[PathBuf]) -> io::Result<Self> {
        let copy_directory = fs::canonicalize(copy_directory)?;
        let mut allowed_roots = vec![copy_directory.clone()];
        for share_target in share_targets {
            allowed_roots.push(fs::canonicalize(share_target)?);
        }
        Ok(Self {
            copy_directory,
            allowed_roots,
        })
    }

    pub(crate) fn option_allowing_once(
        &self,
        request: &RequestPermissionRequest,
    ) -> Option<PermissionOptionId> {
        let every_path_is_inside = paths_named_by(&request.tool_call.fields)
            .into_iter()
            .all(|path| self.contains(path));
        if !every_path_is_inside {
            return None;
        }
        request
            .options
            .iter()
            .find(|option| option.kind == PermissionOptionKind::AllowOnce)
            .map(|option| option.option_id.clone())
    }

    fn contains(&self, path: &Path) -> bool {
        self.without_links(path).is_some_and(|path_without_links| {
            self.allowed_roots
                .iter()
                .any(|allowed_root| path_without_links.starts_with(allowed_root))
        })
    }

    fn without_links(&self, path: &Path) -> Option<PathBuf> {
        let mut path_without_links = self.copy_directory.clone();
        for component in path.components() {
            match component {
                Component::Prefix(_) | Component::RootDir => {
                    path_without_links = PathBuf::from(component.as_os_str());
                }
                Component::CurDir => {}
                Component::ParentDir => {
                    path_without_links.pop();
                }
                Component::Normal(name) => {
                    path_without_links.push(name);
                    match fs::symlink_metadata(&path_without_links) {
                        Ok(_) => path_without_links = fs::canonicalize(&path_without_links).ok()?,
                        Err(absent) if absent.kind() == io::ErrorKind::NotFound => {}
                        Err(_) => return None,
                    }
                }
            }
        }
        Some(path_without_links)
    }
}

pub(crate) fn paths_named_by(tool_call: &ToolCallUpdateFields) -> Vec<&Path> {
    let locations = tool_call
        .locations
        .iter()
        .flatten()
        .map(|location| location.path.as_path());
    let changed_files = tool_call
        .content
        .iter()
        .flatten()
        .filter_map(|content| match content {
            ToolCallContent::Diff(diff) => Some(diff.path.as_path()),
            _ => None,
        });
    locations.chain(changed_files).collect()
}
