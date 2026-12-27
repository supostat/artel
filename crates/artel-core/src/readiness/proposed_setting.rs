use toml_edit::{Item, Table, Value};

use super::runs_of_the_check::LongerLimit;

pub(super) struct ProposedSetting {
    pub(super) section: &'static str,
    pub(super) key: &'static str,
    pub(super) value: Value,
    pub(super) doubt: Option<String>,
}

impl ProposedSetting {
    pub(super) fn time_limit(section: &'static str, limit: LongerLimit) -> Self {
        Self {
            section,
            key: "timeout",
            value: Value::from(format!("{}m", limit.minutes)),
            doubt: limit.doubt,
        }
    }

    pub(super) fn is_declared_in(&self, document: &Table) -> bool {
        document
            .get(self.section)
            .and_then(Item::as_table_like)
            .is_some_and(|section| section.contains_key(self.key))
    }

    pub(super) fn proposal(&self) -> String {
        self.line_with_the_key(self.key)
    }

    pub(super) fn proposal_with_the_section(&self) -> String {
        self.line_with_the_key(&format!("{}.{}", self.section, self.key))
    }

    pub(super) fn comment(&self) -> String {
        format!("# {} = {}\n", self.key, self.value)
    }

    fn line_with_the_key(&self, key: &str) -> String {
        let mark = if self.doubt.is_some() { "# " } else { "" };
        format!("{mark}{key} = {}\n", self.value)
    }
}
