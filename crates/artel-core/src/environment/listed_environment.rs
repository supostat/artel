use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::Path;

use artel_proto::VARIABLE_WITH_THE_PATH_OF_THE_STACK_STATE;

use super::whole_word::has_the_whole_word;
use crate::settings::{AcpAgent, can_be_named_in_a_list};
use crate::text_without_terminal_codes::text_without_terminal_codes;

pub const VARIABLES_PASSED_ALWAYS: [&str; 10] = [
    "PATH", "HOME", "USER", "LOGNAME", "SHELL", "TMPDIR", "LANG", "LC_ALL", "LC_CTYPE", "TZ",
];

const VARIABLES_OF_THE_SHELL_ITSELF: [&str; 4] = ["PWD", "OLDPWD", "SHLVL", "_"];

const VARIABLES_PROGRAMS_MISS_WITHOUT_NAMING_THEM: [&str; 14] = [
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "no_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "CURL_CA_BUNDLE",
    "REQUESTS_CA_BUNDLE",
    "NODE_EXTRA_CA_CERTS",
    "SSH_AUTH_SOCK",
];

#[derive(Clone)]
pub struct ListedEnvironment {
    named_by_the_project: Vec<String>,
    variables: BTreeMap<String, OsString>,
    not_passed: Vec<String>,
}

impl ListedEnvironment {
    pub fn of_commands(
        named_by_the_project: &[String],
        variables_of_the_daemon: impl IntoIterator<Item = (OsString, OsString)>,
    ) -> Self {
        Self::with_named(&[], named_by_the_project, variables_of_the_daemon)
    }

    pub fn of_agent(
        agent: &AcpAgent,
        named_by_the_project: &[String],
        variables_of_the_daemon: impl IntoIterator<Item = (OsString, OsString)>,
    ) -> Self {
        Self::with_named(
            agent.environment_variables(),
            named_by_the_project,
            variables_of_the_daemon,
        )
    }

    pub fn with_the_stack_state_in(mut self, folder: &Path) -> Self {
        self.variables.insert(
            VARIABLE_WITH_THE_PATH_OF_THE_STACK_STATE.to_owned(),
            folder.into(),
        );
        self
    }

    pub fn named_by_the_project(&self) -> &[String] {
        &self.named_by_the_project
    }

    pub fn variables(&self) -> &BTreeMap<String, OsString> {
        &self.variables
    }

    pub fn not_passed(&self) -> &[String] {
        &self.not_passed
    }

    pub fn named_but_not_set(&self) -> Vec<String> {
        let mut looked_at = BTreeSet::new();
        self.named_by_the_project
            .iter()
            .filter(|name| looked_at.insert(*name) && !self.variables.contains_key(*name))
            .cloned()
            .collect()
    }

    pub fn may_be_needed(&self) -> impl Iterator<Item = &String> {
        self.not_passed
            .iter()
            .filter(|name| VARIABLES_PROGRAMS_MISS_WITHOUT_NAMING_THEM.contains(&name.as_str()))
    }

    pub fn hint_after_a_failure(&self, command_and_its_output: &str) -> Option<String> {
        let text = text_without_terminal_codes(command_and_its_output);
        let mentioned: Vec<String> = self
            .not_passed
            .iter()
            .filter(|name| has_the_whole_word(&text, name))
            .cloned()
            .collect();
        let named_but_not_set = self.named_but_not_set();
        let mut hint = String::new();
        if !mentioned.is_empty() {
            hint.push_str(&format!(
                "artel: the command or its output mentions {}: set in arteld but not passed. If the command needs such a variable, name it in `env` of [safety] in config.toml of the project.\n",
                mentioned.join(", ")
            ));
        }
        if !named_but_not_set.is_empty() {
            hint.push_str(&format!(
                "artel: named in `env` of [safety] but not set in arteld: {}. arteld sees a new value only after its restart.\n",
                named_but_not_set.join(", ")
            ));
        }
        Some(hint).filter(|hint| !hint.is_empty())
    }

    fn with_named(
        named_by_the_agent: &[String],
        named_by_the_project: &[String],
        variables_of_the_daemon: impl IntoIterator<Item = (OsString, OsString)>,
    ) -> Self {
        let is_passed = |name: &str| {
            VARIABLES_PASSED_ALWAYS.contains(&name)
                || named_by_the_agent
                    .iter()
                    .chain(named_by_the_project)
                    .any(|named| named == name)
        };
        let (variables, not_passed): (BTreeMap<String, OsString>, BTreeMap<String, OsString>) =
            variables_of_the_daemon
                .into_iter()
                .filter_map(|(name, value)| Some((name.into_string().ok()?, value)))
                .partition(|(name, _)| is_passed(name));
        Self {
            named_by_the_project: named_by_the_project.to_vec(),
            variables,
            not_passed: not_passed
                .into_keys()
                .filter(|name| {
                    can_be_named_in_a_list(name)
                        && !VARIABLES_OF_THE_SHELL_ITSELF.contains(&name.as_str())
                })
                .collect(),
        }
    }
}
