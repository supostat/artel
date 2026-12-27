use std::iter;
use std::ops::Range;

use artel_proto::{CommandSource, MentionedVariable};
use toml_edit::{Document, Item, Table, TomlError, Value};

use super::files_worth_protecting::files_worth_protecting;
use super::proposed_setting::ProposedSetting;
use super::{CommittedFiles, FoundCommands, InstructionFile, RunsOfTheCheck};

const TITLE: &str = "\
# Draft of config.toml, made by `artel project check`.
# A setting stays a comment until the check has seen it work in a working copy.
";
const WORKTREE_SECTION: &str = "worktree";
const GATE_SECTION: &str = "gate";
const SAFETY_SECTION: &str = "safety";
const COMMENT_ABOVE_THE_SETTINGS: &str = "Proposed by `artel project check`:";
const COMMENT_BELOW_A_SECTION_IN_ONE_LINE: &str =
    "Proposed by `artel project check`, to put inside the braces above:";
const COMMENT_ABOVE_THE_GATE: &str =
    "The gate belongs to a step of a workflow template and not to this file:";
const COMMENT_ABOVE_THE_SECRETS: &str =
    "Files that look like secrets, Artel does not read `secret` of this section yet:";
const DOUBT_ABOUT_THE_STACK: &str = "the check never starts a stack by itself";
const DOUBT_ABOUT_THE_PROTECTION: &str = "a change of these files would wait for your answer";
const DOUBT_ABOUT_THE_VARIABLES: &str = "the check went without these variables";
const START_OF_THE_STACK: &str = "docker compose up -d";
const STOP_OF_THE_STACK: &str = "docker compose down";

#[derive(Debug, Clone, Copy)]
pub struct ConfigDraft<'findings> {
    pub files: &'findings CommittedFiles,
    pub found_commands: &'findings FoundCommands,
    pub needed_files: &'findings [String],
    pub instruction_files: &'findings [InstructionFile],
    pub secrets: &'findings [String],
    pub variables_not_passed: &'findings [MentionedVariable],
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

    pub fn text(
        &self,
        config_of_the_human: Option<&str>,
        runs: &RunsOfTheCheck<'_>,
    ) -> Result<String, TomlError> {
        let config = config_of_the_human.unwrap_or(TITLE);
        let document = Document::parse(config)?;
        let mut insertions = Vec::new();
        let mut sections_to_append = String::new();
        for (section, mut settings) in [
            (WORKTREE_SECTION, self.settings_of_the_copies(runs)),
            (GATE_SECTION, self.settings_of_the_gate(runs)),
            (SAFETY_SECTION, self.settings_of_the_safety()),
        ] {
            settings.retain(|setting| !setting.is_declared_in(&document));
            match document.get(section) {
                None => {
                    let lines = lines_missing_in(
                        config,
                        COMMENT_ABOVE_THE_SETTINGS,
                        &settings,
                        ProposedSetting::proposal,
                    );
                    if !lines.is_empty() {
                        sections_to_append.push_str(&format!("\n[{section}]\n{lines}"));
                    }
                }
                Some(item) => insertions.push(Insertion {
                    position: start_of_the_line_after(config, end_of(item)),
                    text: lines_for(item, config, &settings),
                }),
            }
        }
        let mut draft = with_insertions(config, insertions);
        end_the_last_line(&mut draft);
        draft.push_str(&sections_to_append);
        draft.push_str(&self.hints_missing_in(config, runs));
        Ok(draft)
    }

    fn settings_of_the_copies(&self, runs: &RunsOfTheCheck<'_>) -> Vec<ProposedSetting> {
        let installation = self.found_commands.setup();
        let files_to_copy = self.files_to_copy();
        let mut settings = Vec::new();
        if !installation.is_empty() {
            settings.push(ProposedSetting {
                section: WORKTREE_SECTION,
                key: "setup",
                value: list_of(installation),
                doubt: runs.doubt_about_the_setup(installation),
            });
        }
        if !files_to_copy.is_empty() {
            settings.push(ProposedSetting {
                section: WORKTREE_SECTION,
                key: "copy",
                value: list_of(&files_to_copy),
                doubt: runs.doubt_about_the_files_to_copy(),
            });
        }
        settings.extend(
            runs.longer_limit_of_a_copy_script()
                .map(|limit| ProposedSetting::time_limit(WORKTREE_SECTION, limit)),
        );
        if self.files.has_a_compose_file() {
            settings.extend(self.settings_of_the_stack());
        }
        settings
    }

    fn settings_of_the_stack(&self) -> [ProposedSetting; 2] {
        let mut setup = self.found_commands.setup().to_vec();
        setup.push(START_OF_THE_STACK.to_owned());
        [
            ("setup", list_of(&setup)),
            ("teardown", list_of(&[STOP_OF_THE_STACK.to_owned()])),
        ]
        .map(|(key, value)| ProposedSetting {
            section: WORKTREE_SECTION,
            key,
            value,
            doubt: Some(DOUBT_ABOUT_THE_STACK.to_owned()),
        })
    }

    fn settings_of_the_gate(&self, runs: &RunsOfTheCheck<'_>) -> Vec<ProposedSetting> {
        let quick_check = self.found_commands.quick();
        let files_to_protect = files_worth_protecting(self.files);
        let mut settings = Vec::new();
        if !quick_check.is_empty() {
            settings.push(ProposedSetting {
                section: GATE_SECTION,
                key: "quick",
                value: list_of(quick_check),
                doubt: runs.doubt_about_the_quick_check(quick_check),
            });
        }
        if let Some(test_count) = self.found_commands.test_count() {
            settings.push(ProposedSetting {
                section: GATE_SECTION,
                key: "count",
                value: Value::from(test_count),
                doubt: runs.doubt_about_the_test_count(test_count),
            });
        }
        settings.extend(
            runs.longer_limit_of_a_gate_command()
                .map(|limit| ProposedSetting::time_limit(GATE_SECTION, limit)),
        );
        if !files_to_protect.is_empty() {
            settings.push(ProposedSetting {
                section: GATE_SECTION,
                key: "protect",
                value: list_of(&files_to_protect),
                doubt: Some(DOUBT_ABOUT_THE_PROTECTION.to_owned()),
            });
        }
        settings
    }

    fn settings_of_the_safety(&self) -> Vec<ProposedSetting> {
        if self.variables_not_passed.is_empty() {
            return Vec::new();
        }
        let names: Vec<String> = self
            .variables_not_passed
            .iter()
            .map(|variable| variable.name.clone())
            .collect();
        vec![ProposedSetting {
            section: SAFETY_SECTION,
            key: "env",
            value: list_of(&names),
            doubt: Some(DOUBT_ABOUT_THE_VARIABLES.to_owned()),
        }]
    }

    fn hints_missing_in(&self, config: &str, runs: &RunsOfTheCheck<'_>) -> String {
        let gate: Vec<String> = self
            .found_commands
            .gate()
            .iter()
            .filter(|found| found.source != CommandSource::WorkflowTemplate)
            .map(|found| found.command.clone())
            .collect();
        let mut hints = String::new();
        if !gate.is_empty() {
            let doubts: String = gate
                .iter()
                .filter_map(|command| runs.doubt_about_the_gate(command))
                .map(|doubt| format!("\n# Keep in mind, {doubt}."))
                .collect();
            hints.push_str(&hint_missing_in(
                config,
                &format!("{COMMENT_ABOVE_THE_GATE}{doubts}"),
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

fn list_of(texts: &[String]) -> Value {
    Value::from_iter(texts.iter().map(String::as_str))
}

fn lines_for(section: &Item, config: &str, settings: &[ProposedSetting]) -> String {
    let is_written_with_dots = section.as_table().is_some_and(Table::is_dotted);
    let (explanation, line_of): (&str, fn(&ProposedSetting) -> String) =
        if section.is_inline_table() {
            (
                COMMENT_BELOW_A_SECTION_IN_ONE_LINE,
                ProposedSetting::comment,
            )
        } else if is_written_with_dots {
            (
                COMMENT_ABOVE_THE_SETTINGS,
                ProposedSetting::proposal_with_the_section,
            )
        } else {
            (COMMENT_ABOVE_THE_SETTINGS, ProposedSetting::proposal)
        };
    lines_missing_in(config, explanation, settings, line_of)
}

fn lines_missing_in(
    config: &str,
    explanation: &str,
    settings: &[ProposedSetting],
    line_of: fn(&ProposedSetting) -> String,
) -> String {
    let (proven, doubtful): (Vec<&ProposedSetting>, Vec<&ProposedSetting>) =
        settings.iter().partition(|setting| setting.doubt.is_none());
    let mut lines = String::new();
    let mut explained_doubt = None;
    for setting in proven.into_iter().chain(doubtful) {
        let line = line_of(setting);
        let is_a_comment_of_the_config = line.starts_with('#') && config.contains(&line);
        if is_a_comment_of_the_config {
            continue;
        }
        let doubt = setting.doubt.as_deref();
        if let Some(doubt) = doubt.filter(|_| doubt != explained_doubt) {
            lines.push_str(&format!("# Not turned on, {doubt}:\n"));
            explained_doubt = Some(doubt);
        }
        lines.push_str(&line);
    }
    if lines.is_empty() {
        lines
    } else {
        format!("# {explanation}\n{lines}")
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
