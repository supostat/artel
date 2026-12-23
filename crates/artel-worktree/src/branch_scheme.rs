use super::CopySettingsError;

const NUMBER_PLACEHOLDER: &str = "{number}";
const SLUG_PLACEHOLDER: &str = "{slug}";
const SLUG_LENGTH_LIMIT: usize = 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BranchScheme {
    scheme: String,
}

impl BranchScheme {
    pub(crate) fn parse(scheme: &str) -> Result<Self, CopySettingsError> {
        let text_between_placeholders = scheme
            .replace(NUMBER_PLACEHOLDER, "")
            .replace(SLUG_PLACEHOLDER, "");
        if scheme.is_empty() || text_between_placeholders.contains(['{', '}']) {
            return Err(CopySettingsError::InvalidValue {
                key: "branch",
                expected: "a branch name whose only placeholders are {number} and {slug}",
            });
        }
        Ok(Self {
            scheme: scheme.to_owned(),
        })
    }

    pub(crate) fn branch_of(&self, task: u64, title: &str) -> String {
        self.scheme
            .replace(NUMBER_PLACEHOLDER, &task.to_string())
            .replace(SLUG_PLACEHOLDER, &slug_of(title))
    }
}

fn slug_of(title: &str) -> String {
    let mut slug = title
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>()
        .join("-");
    slug.truncate(SLUG_LENGTH_LIMIT);
    slug.trim_end_matches('-').to_owned()
}
