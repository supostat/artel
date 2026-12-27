use std::collections::BTreeMap;
use std::ffi::OsString;

pub const VARIABLES_PASSED_ALWAYS: [&str; 10] = [
    "PATH", "HOME", "USER", "LOGNAME", "SHELL", "TMPDIR", "LANG", "LC_ALL", "LC_CTYPE", "TZ",
];

#[derive(Clone)]
pub struct ListedEnvironment {
    variables: BTreeMap<String, OsString>,
}

impl ListedEnvironment {
    pub fn of_commands(
        named_by_the_project: &[String],
        value_in_the_daemon: impl Fn(&str) -> Option<OsString>,
    ) -> Self {
        let variables = VARIABLES_PASSED_ALWAYS
            .into_iter()
            .chain(named_by_the_project.iter().map(String::as_str))
            .filter_map(|name| Some((name.to_owned(), value_in_the_daemon(name)?)))
            .collect();
        Self { variables }
    }

    pub fn variables(&self) -> &BTreeMap<String, OsString> {
        &self.variables
    }
}
