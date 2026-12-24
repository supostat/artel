use super::CopySettingsError;
use super::title_slug::slug_of;

const NUMBER_PLACEHOLDER: &str = "{number}";
const SLUG_PLACEHOLDER: &str = "{slug}";
const SEPARATORS: [char; 4] = ['-', '_', '/', '.'];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BranchScheme {
    scheme: String,
}

impl BranchScheme {
    pub(crate) fn parse(scheme: &str) -> Result<Self, CopySettingsError> {
        let text_between_placeholders = scheme
            .replace(NUMBER_PLACEHOLDER, "")
            .replace(SLUG_PLACEHOLDER, "");
        if text_between_placeholders.contains(['{', '}']) {
            return Err(CopySettingsError::InvalidValue {
                key: "branch",
                expected: "a branch name whose only placeholders are {number} and {slug}",
            });
        }
        if !scheme.contains(NUMBER_PLACEHOLDER) {
            return Err(CopySettingsError::InvalidValue {
                key: "branch",
                expected: "a branch name with {number} in it, because tasks with the same title \
                           would share one branch without it",
            });
        }
        Ok(Self {
            scheme: scheme.to_owned(),
        })
    }

    pub(crate) fn branch_of(&self, task: u64, title: &str) -> String {
        let slug = slug_of(title);
        let scheme = if slug.is_empty() {
            without_the_slug(&self.scheme)
        } else {
            self.scheme.replace(SLUG_PLACEHOLDER, &slug)
        };
        scheme.replace(NUMBER_PLACEHOLDER, &task.to_string())
    }
}

fn without_the_slug(scheme: &str) -> String {
    let mut parts = scheme.split(SLUG_PLACEHOLDER);
    let mut joined = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let ends_a_name = part.is_empty() || part.starts_with(SEPARATORS);
        if joined.is_empty() {
            joined.push_str(part.strip_prefix(SEPARATORS).unwrap_or(part));
        } else {
            if ends_a_name && joined.ends_with(SEPARATORS) {
                joined.pop();
            }
            joined.push_str(part);
        }
    }
    joined
}
