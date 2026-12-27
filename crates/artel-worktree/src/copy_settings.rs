use std::path::{Component, Path, PathBuf};

use toml::{Table, Value};

use super::CopySettingsError;
use super::branch_scheme::BranchScheme;

const DEFAULT_BRANCH_SCHEME: &str = "task/{number}-{slug}";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopySettings {
    root: Option<PathBuf>,
    branch: BranchScheme,
    base: Option<String>,
    setup: Vec<String>,
    teardown: Vec<String>,
    share: Vec<String>,
    copy: Vec<String>,
}

impl CopySettings {
    pub fn without_a_section() -> Result<Self, CopySettingsError> {
        Self::from_section(&Table::new())
    }

    pub fn from_section(section: &Table) -> Result<Self, CopySettingsError> {
        let mut settings = Self {
            root: None,
            branch: BranchScheme::parse(DEFAULT_BRANCH_SCHEME)?,
            base: None,
            setup: Vec::new(),
            teardown: Vec::new(),
            share: Vec::new(),
            copy: Vec::new(),
        };
        for (key, value) in section {
            match key.as_str() {
                "root" => settings.root = Some(absolute_path("root", value)?),
                "branch" => settings.branch = BranchScheme::parse(text("branch", value)?)?,
                "base" => settings.base = Some(text("base", value)?.to_owned()),
                "setup" => settings.setup = texts("setup", value)?,
                "teardown" => settings.teardown = texts("teardown", value)?,
                "share" => settings.share = paths_inside_the_repository("share", value)?,
                "copy" => settings.copy = paths_inside_the_repository("copy", value)?,
                _ => return Err(CopySettingsError::UnknownKey { key: key.clone() }),
            }
        }
        Ok(settings)
    }

    pub(crate) fn with_copy(self, copy: Vec<String>) -> Self {
        Self { copy, ..self }
    }

    pub fn setup(&self) -> &[String] {
        &self.setup
    }

    pub fn teardown(&self) -> &[String] {
        &self.teardown
    }

    pub(crate) fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    pub(crate) fn branch(&self) -> &BranchScheme {
        &self.branch
    }

    pub(crate) fn base(&self) -> Option<&str> {
        self.base.as_deref()
    }

    pub(crate) fn share(&self) -> &[String] {
        &self.share
    }

    pub(crate) fn copy(&self) -> &[String] {
        &self.copy
    }
}

fn text<'value>(key: &'static str, value: &'value Value) -> Result<&'value str, CopySettingsError> {
    value.as_str().ok_or(CopySettingsError::InvalidValue {
        key,
        expected: "a string",
    })
}

fn texts(key: &'static str, value: &Value) -> Result<Vec<String>, CopySettingsError> {
    let refusal = CopySettingsError::InvalidValue {
        key,
        expected: "a list of strings",
    };
    let Some(values) = value.as_array() else {
        return Err(refusal);
    };
    values
        .iter()
        .map(|value| value.as_str().map(str::to_owned).ok_or(refusal.clone()))
        .collect()
}

fn absolute_path(key: &'static str, value: &Value) -> Result<PathBuf, CopySettingsError> {
    match value.as_str().map(Path::new) {
        Some(path) if path.is_absolute() => Ok(path.to_owned()),
        _ => Err(CopySettingsError::InvalidValue {
            key,
            expected: "an absolute path",
        }),
    }
}

fn paths_inside_the_repository(
    key: &'static str,
    value: &Value,
) -> Result<Vec<String>, CopySettingsError> {
    let refusal = CopySettingsError::InvalidValue {
        key,
        expected: "a list of paths inside the repository",
    };
    let Some(values) = value.as_array() else {
        return Err(refusal);
    };
    values
        .iter()
        .map(|value| {
            value
                .as_str()
                .and_then(path_of_plain_names)
                .ok_or(refusal.clone())
        })
        .collect()
}

fn path_of_plain_names(path: &str) -> Option<String> {
    let names = Path::new(path)
        .components()
        .map(|component| match component {
            Component::Normal(name) => name.to_str(),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    if names.is_empty() {
        return None;
    }
    Some(names.join("/"))
}
