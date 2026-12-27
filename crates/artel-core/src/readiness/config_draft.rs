use std::iter;
use std::ops::Range;

use artel_proto::CommandSource;
use toml_edit::{Document, Item, Table, TomlError, Value};

use super::{CommittedFiles, FoundCommands, InstructionFile};

const TITLE: &str = "\
# Draft of config.toml, made by `artel project check`.
# A setting stays a comment until the check has seen it work in a working copy.
";
const COMMENT_ABOVE_THE_SETTINGS: &str = "Proposed by `artel project check`:";
const COMMENT_BELOW_A_SECTION_IN_ONE_LINE: &str =
    "Proposed by `artel project check`, to put inside the braces above:";
const COMMENT_ABOVE_THE_GATE: &str =
    "The gate belongs to a step of a workflow template and not to this file:";
const COMMENT_ABOVE_THE_SECRETS: &str =
    "Files that look like secrets, Artel does not read this section yet:";
const START_OF_THE_STACK: &str = "docker compose up -d";
const STOP_OF_THE_STACK: &str = "docker compose down";

#[derive(Debug, Clone, Copy)]
pub struct ConfigDraft<'findings> {
    pub files: &'findings CommittedFiles,
    pub found_commands: &'findings FoundCommands,
    pub needed_files: &'findings [String],
    pub instruction_files: &'findings [InstructionFile],
    pub secrets: &'findings [String],
}

struct ProposedSetting {
    section: &'static str,
    key: &'static str,
    values: Vec<String>,
}

struct Insertion {
    position: usize,
    text: String,
}

impl ConfigDraft<'_> {
    pub fn files_to_copy(&self) -> Vec<String> {
        let mut files_to_copy = self.needed_files.to_vec();
        for file in self.instruction_files.iter().filter(|file| !file.is_in_git) {
            if !files_to_copy.contains(&file.path) {
                files_to_copy.push(file.path.clone());
            }
        }
        files_to_copy
    }

    pub fn text(&self, config_of_the_human: Option<&str>) -> Result<String, TomlError> {
        let config = config_of_the_human.unwrap_or(TITLE);
        let document = Document::parse(config)?;
        let mut insertions = Vec::new();
        let mut sections_to_append = String::new();
        for section in ["worktree", "gate"] {
            let settings: Vec<ProposedSetting> = self
                .settings_of(section)
                .into_iter()
                .filter(|setting| !declares(&document, setting))
                .collect();
            match document.get(section) {
                None => {
                    let comments = comments_missing_in(
                        config,
                        COMMENT_ABOVE_THE_SETTINGS,
                        settings.iter().map(ProposedSetting::assignment),
                    );
                    if !comments.is_empty() {
                        sections_to_append.push_str(&format!("\n[{section}]\n{comments}"));
                    }
                }
                Some(item) => insertions.push(Insertion {
                    position: start_of_the_line_after(config, end_of(item)),
                    text: comments_for(item, config, &settings),
                }),
            }
        }
        let mut draft = with_insertions(config, insertions);
        end_the_last_line(&mut draft);
        draft.push_str(&sections_to_append);
        draft.push_str(&self.hints_missing_in(config));
        Ok(draft)
    }

    fn settings_of(&self, section: &'static str) -> Vec<ProposedSetting> {
        let has_a_stack = self.files.has_a_compose_file();
        let stack_command = |command: &str| has_a_stack.then(|| command.to_owned());
        let values_by_key = match section {
            "worktree" => vec![
                (
                    "setup",
                    self.found_commands
                        .setup()
                        .iter()
                        .cloned()
                        .chain(stack_command(START_OF_THE_STACK))
                        .collect(),
                ),
                (
                    "teardown",
                    stack_command(STOP_OF_THE_STACK).into_iter().collect(),
                ),
                ("copy", self.files_to_copy()),
            ],
            _ => vec![("quick", self.found_commands.quick().to_vec())],
        };
        values_by_key
            .into_iter()
            .filter(|(_, values): &(_, Vec<String>)| !values.is_empty())
            .map(|(key, values)| ProposedSetting {
                section,
                key,
                values,
            })
            .collect()
    }

    fn hints_missing_in(&self, config: &str) -> String {
        let gate: Vec<String> = self
            .found_commands
            .gate()
            .iter()
            .filter(|found| found.source != CommandSource::WorkflowTemplate)
            .map(|found| found.command.clone())
            .collect();
        let mut hints = String::new();
        if !gate.is_empty() {
            hints.push_str(&hint_missing_in(
                config,
                COMMENT_ABOVE_THE_GATE,
                &format!("gate = {}", list_of(&gate)),
            ));
        }
        if !self.secrets.is_empty() {
            hints.push_str(&hint_missing_in(
                config,
                COMMENT_ABOVE_THE_SECRETS,
                &format!("[safety]\nsecret = {}", list_of(self.secrets)),
            ));
        }
        hints
    }
}

impl ProposedSetting {
    fn assignment(&self) -> String {
        format!("{} = {}", self.key, list_of(&self.values))
    }

    fn assignment_with_the_section(&self) -> String {
        format!("{}.{}", self.section, self.assignment())
    }
}

fn list_of(texts: &[String]) -> String {
    Value::from_iter(texts.iter().map(String::as_str)).to_string()
}

fn declares(document: &Table, setting: &ProposedSetting) -> bool {
    document
        .get(setting.section)
        .and_then(Item::as_table_like)
        .is_some_and(|section| section.contains_key(setting.key))
}

fn comments_for(section: &Item, config: &str, settings: &[ProposedSetting]) -> String {
    let is_written_with_dots = section.as_table().is_some_and(Table::is_dotted);
    let explanation = if section.is_inline_table() {
        COMMENT_BELOW_A_SECTION_IN_ONE_LINE
    } else {
        COMMENT_ABOVE_THE_SETTINGS
    };
    let assignments = settings.iter().map(|setting| {
        if is_written_with_dots {
            setting.assignment_with_the_section()
        } else {
            setting.assignment()
        }
    });
    comments_missing_in(config, explanation, assignments)
}

fn comments_missing_in(
    config: &str,
    explanation: &str,
    assignments: impl Iterator<Item = String>,
) -> String {
    let comments: String = assignments
        .map(|assignment| commented(&assignment))
        .filter(|comment| !config.contains(comment.as_str()))
        .collect();
    if comments.is_empty() {
        comments
    } else {
        format!("# {explanation}\n{comments}")
    }
}

fn hint_missing_in(config: &str, explanation: &str, hint: &str) -> String {
    let hint = commented(hint);
    if config.contains(&hint) {
        return String::new();
    }
    format!("\n# {explanation}\n{hint}")
}

fn commented(text: &str) -> String {
    text.lines().map(|line| format!("# {line}\n")).collect()
}

fn end_of(section: &Item) -> usize {
    let end = |span: Option<Range<usize>>| span.map_or(0, |span| span.end);
    section
        .as_table()
        .into_iter()
        .flat_map(Table::iter)
        .map(|(_, value)| end(value.span()))
        .chain(iter::once(end(section.span())))
        .max()
        .unwrap_or(0)
}

fn start_of_the_line_after(text: &str, position: usize) -> usize {
    text[position..]
        .find('\n')
        .map_or(text.len(), |distance| position + distance + 1)
}

fn with_insertions(config: &str, mut insertions: Vec<Insertion>) -> String {
    insertions.sort_by_key(|insertion| insertion.position);
    let mut draft = String::new();
    let mut copied_to = 0;
    for insertion in insertions
        .iter()
        .filter(|insertion| !insertion.text.is_empty())
    {
        draft.push_str(&config[copied_to..insertion.position]);
        end_the_last_line(&mut draft);
        draft.push_str(&insertion.text);
        copied_to = insertion.position;
    }
    draft.push_str(&config[copied_to..]);
    draft
}

fn end_the_last_line(text: &mut String) {
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
}
