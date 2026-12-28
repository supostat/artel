use super::ScenarioError;
use super::action::Action;
use super::scenario_table::ScenarioTable;

#[derive(Debug)]
pub(crate) struct Turn {
    expect: Vec<String>,
    actions: Vec<Action>,
    actions_after_the_end: Vec<Action>,
}

impl Turn {
    pub(crate) fn parse(table: &ScenarioTable<'_>) -> Result<Self, ScenarioError> {
        table.refuse_keys_other_than(&["expect", "action", "action_after_the_end"])?;
        Ok(Self {
            expect: table.texts("expect")?,
            actions: actions_in(table, "action")?,
            actions_after_the_end: actions_in(table, "action_after_the_end")?,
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

    pub(crate) fn actions_after_the_end(&self) -> &[Action] {
        &self.actions_after_the_end
    }
}

fn actions_in(table: &ScenarioTable<'_>, key: &str) -> Result<Vec<Action>, ScenarioError> {
    table.tables(key)?.iter().map(Action::parse).collect()
}
