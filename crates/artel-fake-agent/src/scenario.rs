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
    starts_tool_servers: bool,
    modes: Vec<String>,
    refused_modes: Vec<String>,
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
        table.refuse_keys_other_than(&[
            "load_session",
            "tool_servers",
            "modes",
            "refused_modes",
            "turn",
        ])?;
        Ok(Self {
            load_session: table.flag("load_session")?,
            starts_tool_servers: match table.optional_text("tool_servers")?.as_deref() {
                None | Some("ignore") => false,
                Some("start") => true,
                Some(_) => {
                    return Err(ScenarioError::InvalidValue {
                        field: table.field("tool_servers"),
                        expected: "one of start, ignore",
                    });
                }
            },
            modes: table.texts("modes")?,
            refused_modes: table.texts("refused_modes")?,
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

    pub(crate) fn starts_tool_servers(&self) -> bool {
        self.starts_tool_servers
    }

    pub(crate) fn modes(&self) -> &[String] {
        &self.modes
    }

    pub(crate) fn takes_mode(&self, mode: &str) -> bool {
        let names_the_mode = |known: &String| known == mode;
        self.modes.iter().any(names_the_mode) && !self.refused_modes.iter().any(names_the_mode)
    }

    pub(crate) fn turn(&self, number: u64) -> Option<Arc<Turn>> {
        let index = usize::try_from(number.checked_sub(1)?).ok()?;
        self.turns.get(index).cloned()
    }

    pub(crate) fn turn_count(&self) -> usize {
        self.turns.len()
    }
}
