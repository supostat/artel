use std::collections::BTreeMap;
use std::ffi::OsString;

use crate::settings::AcpAgent;

pub const VARIABLES_PASSED_ALWAYS: [&str; 10] = [
    "PATH", "HOME", "USER", "LOGNAME", "SHELL", "TMPDIR", "LANG", "LC_ALL", "LC_CTYPE", "TZ",
];

#[derive(Clone)]
pub struct ListedEnvironment {
    named_by_the_project: Vec<String>,
    variables: BTreeMap<String, OsString>,
}

impl ListedEnvironment {
    pub fn of_commands(
        named_by_the_project: &[String],
        value_in_the_daemon: impl Fn(&str) -> Option<OsString>,
    ) -> Self {
        Self::with_named(&[], named_by_the_project, value_in_the_daemon)
    }

    pub fn of_agent(
        agent: &AcpAgent,
        named_by_the_project: &[String],
        value_in_the_daemon: impl Fn(&str) -> Option<OsString>,
    ) -> Self {
        Self::with_named(
            agent.environment_variables(),
            named_by_the_project,
            value_in_the_daemon,
        )
    }

    pub fn named_by_the_project(&self) -> &[String] {
        &self.named_by_the_project
    }

    pub fn variables(&self) -> &BTreeMap<String, OsString> {
        &self.variables
    }

    fn with_named(
        named_by_the_agent: &[String],
        named_by_the_project: &[String],
        value_in_the_daemon: impl Fn(&str) -> Option<OsString>,
    ) -> Self {
        let variables = VARIABLES_PASSED_ALWAYS
            .into_iter()
            .chain(named_by_the_agent.iter().map(String::as_str))
            .chain(named_by_the_project.iter().map(String::as_str))
            .filter_map(|name| Some((name.to_owned(), value_in_the_daemon(name)?)))
            .collect();
        Self {
            named_by_the_project: named_by_the_project.to_vec(),
            variables,
        }
    }
}
