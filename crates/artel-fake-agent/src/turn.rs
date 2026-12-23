use super::ScenarioError;
use super::action::Action;
use super::scenario_table::ScenarioTable;

#[derive(Debug)]
pub(crate) struct Turn {
    expect: Vec<String>,
    actions: Vec<Action>,
}

impl Turn {
    pub(crate) fn parse(table: &ScenarioTable<'_>) -> Result<Self, ScenarioError> {
        table.refuse_keys_other_than(&["expect", "action"])?;
        Ok(Self {
            expect: table.texts("expect")?,
            actions: table
                .tables("action")?
                .iter()
                .map(Action::parse)
                .collect::<Result<_, _>>()?,
        })
    }

    pub(crate) fn expectations_missing_in<'turn>(&'turn self, prompt: &str) -> Vec<&'turn str> {
        self.expect
            .iter()
            .map(String::as_str)
            .filter(|expected| !prompt.contains(expected))
            .collect()
    }

    pub(crate) fn actions(&self) -> &[Action] {
        &self.actions
    }
}
