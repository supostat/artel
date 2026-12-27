use std::fmt::{self, Display, Formatter};

use artel_proto::CommandKind;

const WORDS_BEFORE_THE_PROGRAM: [&str; 6] = ["$", ">", "command", "env", "exec", "time"];

const PACKAGE_MANAGERS: [&str; 4] = ["bun", "npm", "pnpm", "yarn"];
const PACKAGE_MANAGER_FLAGS_WITH_A_VALUE: [&str; 8] = [
    "--cwd",
    "--dir",
    "--filter",
    "--prefix",
    "--workspace",
    "-C",
    "-F",
    "-w",
];
const COMMANDS_OF_BUN_WITH_THE_NAME_OF_A_SCRIPT: [&str; 2] = ["build", "test"];
const RUNS_OF_A_SCRIPT: [&str; 2] = ["run", "run-script"];
const RUNS_OF_A_PROGRAM: [&str; 3] = ["dlx", "exec", "x"];
const RUNNERS_OF_A_PROGRAM: [&str; 2] = ["bunx", "npx"];

const PROGRAMS_THAT_TEST: [&str; 4] = ["jest", "mocha", "rspec", "vitest"];
const PROGRAMS_THAT_LINT: [&str; 7] = [
    "biome",
    "eslint",
    "oxlint",
    "prettier",
    "rubocop",
    "standardrb",
    "stylelint",
];
const PROGRAMS_THAT_BUILD: [&str; 2] = ["tsc", "webpack"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ToolCall {
    tool: String,
    action: Option<String>,
    kind: CommandKind,
}

impl ToolCall {
    pub(super) fn all_in(command_line: &str) -> Vec<Self> {
        command_line
            .split(['\n', ';', '&', '|'])
            .filter_map(|command| {
                let words: Vec<&str> = command.split_whitespace().collect();
                Self::in_words(without_words_before_the_program(&words))
            })
            .collect()
    }

    pub(super) fn kind(&self) -> CommandKind {
        self.kind
    }

    fn new(tool: &str, action: Option<&str>, kind: CommandKind) -> Self {
        Self {
            tool: tool.to_owned(),
            action: action.map(str::to_owned),
            kind,
        }
    }

    fn in_words(words: &[&str]) -> Option<Self> {
        let (program, arguments) = words.split_first()?;
        let program = program
            .rsplit_once('/')
            .map_or(*program, |(_, program)| program);
        match program {
            "cargo" => Self::of_cargo(arguments),
            "make" | "just" => {
                let target = first_word_that_is_not_a_flag(arguments)?;
                Some(Self::new(program, Some(target), kind_named(target)?))
            }
            "bundle" => match arguments {
                ["exec", words @ ..] => Self::in_words(words),
                _ => None,
            },
            "rails" | "rake" => {
                let task = first_word_that_is_not_a_flag(arguments)?;
                let is_a_run_of_tests = matches!(name_without_its_variant(task), "test" | "spec");
                is_a_run_of_tests.then(|| Self::new(program, Some(task), CommandKind::Tests))
            }
            _ if RUNNERS_OF_A_PROGRAM.contains(&program) => {
                Self::in_words(from_the_first_word_that_is_not_a_flag(arguments))
            }
            _ if PACKAGE_MANAGERS.contains(&program) => {
                Self::of_a_package_manager(program, arguments)
            }
            _ => Self::of_a_program_with_one_purpose(program, arguments),
        }
    }

    fn of_cargo(arguments: &[&str]) -> Option<Self> {
        let words: Vec<&str> = arguments
            .iter()
            .copied()
            .filter(|word| !word.starts_with(['+', '-']))
            .collect();
        let (action, kind) = match words.as_slice() {
            ["build" | "b", ..] => ("build", CommandKind::Build),
            ["check" | "c", ..] => ("check", CommandKind::Build),
            ["test" | "t", ..] => ("test", CommandKind::Tests),
            ["nextest", "run" | "r", ..] => ("nextest run", CommandKind::Tests),
            ["clippy", ..] => ("clippy", CommandKind::Linter),
            ["fmt", ..] => ("fmt", CommandKind::Linter),
            _ => return None,
        };
        Some(Self::new("cargo", Some(action), kind))
    }

    fn of_a_package_manager(program: &str, arguments: &[&str]) -> Option<Self> {
        let words = without_flags_of_the_package_manager(arguments);
        match words {
            [run, words @ ..] if RUNS_OF_A_SCRIPT.contains(run) => {
                let script = first_word_that_is_not_a_flag(words)?;
                let kind = kind_named(script)?;
                if program == "bun" && COMMANDS_OF_BUN_WITH_THE_NAME_OF_A_SCRIPT.contains(&script) {
                    let run_of_the_script = format!("run {script}");
                    return Some(Self::new(program, Some(&run_of_the_script), kind));
                }
                Some(Self::new(program, Some(script), kind))
            }
            [run, words @ ..] if RUNS_OF_A_PROGRAM.contains(run) => {
                Self::in_words(from_the_first_word_that_is_not_a_flag(words))
            }
            ["workspace", _name, words @ ..] => Self::of_a_package_manager(program, words),
            [script, ..] => match kind_named(script) {
                Some(kind) => Some(Self::new(program, Some(script), kind)),
                None => Self::of_a_program_with_one_purpose(script, &words[1..]),
            },
            [] => None,
        }
    }

    fn of_a_program_with_one_purpose(program: &str, arguments: &[&str]) -> Option<Self> {
        if PROGRAMS_THAT_TEST.contains(&program) {
            return Some(Self::new(program, None, CommandKind::Tests));
        }
        if PROGRAMS_THAT_LINT.contains(&program) {
            return Some(Self::new(program, None, CommandKind::Linter));
        }
        if PROGRAMS_THAT_BUILD.contains(&program) {
            return Some(Self::new(program, None, CommandKind::Build));
        }
        match (program, first_word_that_is_not_a_flag(arguments)?) {
            ("playwright", "test") => Some(Self::new(program, Some("test"), CommandKind::Tests)),
            ("next" | "vite", "build") => {
                Some(Self::new(program, Some("build"), CommandKind::Build))
            }
            _ => None,
        }
    }
}

impl Display for ToolCall {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.tool)?;
        match &self.action {
            Some(action) => write!(formatter, " {action}"),
            None => Ok(()),
        }
    }
}

fn kind_named(name: &str) -> Option<CommandKind> {
    match name_without_its_variant(name) {
        "build" => Some(CommandKind::Build),
        "test" | "tests" => Some(CommandKind::Tests),
        "lint" | "typecheck" => Some(CommandKind::Linter),
        _ => None,
    }
}

fn name_without_its_variant(name: &str) -> &str {
    name.split_once([':', '-']).map_or(name, |(name, _)| name)
}

fn without_words_before_the_program<'words, 'text>(
    words: &'words [&'text str],
) -> &'words [&'text str] {
    let position_of_the_program = words
        .iter()
        .position(|word| {
            !WORDS_BEFORE_THE_PROGRAM.contains(word) && !assigns_an_environment_variable(word)
        })
        .unwrap_or(words.len());
    &words[position_of_the_program..]
}

fn assigns_an_environment_variable(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty()
            && name
                .chars()
                .all(|character| character.is_ascii_alphanumeric() || character == '_')
    })
}

fn from_the_first_word_that_is_not_a_flag<'words, 'text>(
    words: &'words [&'text str],
) -> &'words [&'text str] {
    let position = words
        .iter()
        .position(|word| !word.starts_with('-'))
        .unwrap_or(words.len());
    &words[position..]
}

fn first_word_that_is_not_a_flag<'text>(words: &[&'text str]) -> Option<&'text str> {
    from_the_first_word_that_is_not_a_flag(words)
        .first()
        .copied()
}

fn without_flags_of_the_package_manager<'words, 'text>(
    mut words: &'words [&'text str],
) -> &'words [&'text str] {
    while let [flag, rest @ ..] = words {
        if !flag.starts_with('-') {
            break;
        }
        words = match rest {
            [_value, rest @ ..] if PACKAGE_MANAGER_FLAGS_WITH_A_VALUE.contains(flag) => rest,
            _ => rest,
        };
    }
    words
}
