use std::fs;
use std::path::Path;
use std::sync::Arc;

use toml::Table;

use super::ScenarioError;
use super::scenario_table::ScenarioTable;
use super::turn::Turn;

#[derive(Debug)]
pub struct Scenario {
    load_session: bool,
    turns: Vec<Arc<Turn>>,
}

impl Scenario {
    pub fn read(path: &Path) -> Result<Self, ScenarioError> {
        let text =
            fs::read_to_string(path).map_err(|source| ScenarioError::Unreadable { source })?;
        let document = text
            .parse::<Table>()
            .map_err(|source| ScenarioError::NotToml { source })?;
        let table = ScenarioTable::root(&document);
        table.refuse_keys_other_than(&["load_session", "turn"])?;
        Ok(Self {
            load_session: table.flag("load_session")?,
            turns: table
                .tables("turn")?
                .iter()
                .map(|turn| Turn::parse(turn).map(Arc::new))
                .collect::<Result<_, _>>()?,
        })
    }

    pub(crate) fn load_session(&self) -> bool {
        self.load_session
    }

    pub(crate) fn turn(&self, number: u64) -> Option<Arc<Turn>> {
        let index = usize::try_from(number.checked_sub(1)?).ok()?;
        self.turns.get(index).cloned()
    }

    pub(crate) fn turn_count(&self) -> usize {
        self.turns.len()
    }
}
