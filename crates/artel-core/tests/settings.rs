use std::fs;
use std::path::{Path, PathBuf};

use artel_core::data_directory::{AcceptedFiles, DataDirectory};
use artel_core::settings::{
    AgentDescription, CopyTerm, DecisionMode, ProjectSettings, SettingsError, SharedSettings,
};
use jiff::Timestamp;
use tempfile::TempDir;
use toml::Value;

const AGENTS: &str = r#"
[agents.claude]
kind = "acp"
command = ["claude-acp"]

[agents.codex]
kind = "acp"
command = ["codex-acp"]
"#;

struct SettingsOnDisk {
    temporary_directory: TempDir,
}

impl SettingsOnDisk {
    fn without_config_files() -> Self {
        Self {
            temporary_directory: tempfile::tempdir().unwrap(),
        }
    }

    fn with_shared_config(shared_config: &str) -> Self {
        let settings_on_disk = Self::without_config_files();
        fs::create_dir_all(settings_on_disk.config_directory()).unwrap();
        fs::write(settings_on_disk.shared_config_file(), shared_config).unwrap();
        settings_on_disk
    }

    fn with_project_config(shared_config: &str, project_config: &str) -> Self {
        let settings_on_disk = Self::with_shared_config(shared_config);
        let project_config_file = settings_on_disk.project_config_file();
        fs::create_dir_all(project_config_file.parent().unwrap()).unwrap();
        fs::write(project_config_file, project_config).unwrap();
        settings_on_disk
    }

    fn config_directory(&self) -> PathBuf {
        self.temporary_directory.path().join("config")
    }

    fn shared_config_file(&self) -> PathBuf {
        self.config_directory().join("config.toml")
    }

    fn home_directory(&self) -> PathBuf {
        self.temporary_directory.path().join("home")
    }

    fn data_directory_root(&self) -> PathBuf {
        self.temporary_directory.path().join("data")
    }

    fn project_config_file(&self) -> PathBuf {
        self.data_directory_root().join("projects/demo/config.toml")
    }

    fn load_shared(&self) -> Result<SharedSettings, SettingsError> {
        SharedSettings::load(&self.config_directory(), &self.home_directory())
    }

    fn load_project(&self) -> Result<ProjectSettings, SettingsError> {
        let data_directory = DataDirectory::initialize(self.data_directory_root()).unwrap();
        let project_directory = data_directory.project_directory("demo").unwrap();
        let accepted_files = AcceptedFiles::taken_from_the_disk(&data_directory).unwrap();
        ProjectSettings::load(
            &project_directory,
            &self.load_shared().unwrap(),
            &accepted_files,
        )
    }
}

fn shared_refusal(shared_config: &str) -> SettingsError {
    SettingsOnDisk::with_shared_config(shared_config)
        .load_shared()
        .unwrap_err()
}

fn project_refusal(shared_config: &str, project_config: &str) -> SettingsError {
    SettingsOnDisk::with_project_config(shared_config, project_config)
        .load_project()
        .unwrap_err()
}

fn assert_names_field(refusal: &SettingsError, field: &str) {
    let message = refusal.to_string();
    assert!(
        message.contains(&format!("field `{field}` of ")),
        "{message}"
    );
}

fn candidate_names(settings_roles: &artel_core::settings::Roles, role: &str) -> Vec<String> {
    settings_roles
        .role(role)
        .unwrap()
        .candidates()
        .iter()
        .map(|candidate| candidate.name().to_owned())
        .collect()
}

#[test]
fn shared_config_describes_data_directory_agents_roles_and_projects() {
    let settings_on_disk = SettingsOnDisk::with_shared_config(
        r#"
data_dir = "/srv/artel"

[agents.claude]
kind = "acp"
command = ["claude-acp", "--stdio"]
args = ["--no-memory"]
model = "opus"
permission_mode = "default"
env = ["HOME", "PATH"]

[agents.local-small]
kind = "model"
endpoint = "http://localhost:11434"
model = "small"
key_env = "MODEL_KEY"

[roles]
implement = ["claude"]
review = { candidates = ["claude"], not_same_as = "implement" }
memory = ["local-small"]

[projects.demo]
path = "/work/demo"
"#,
    );

    let shared_settings = settings_on_disk.load_shared().unwrap();

    assert_eq!(shared_settings.data_directory(), Path::new("/srv/artel"));
    let Some(AgentDescription::Acp(claude)) = shared_settings.agent("claude") else {
        panic!("claude is not an ACP agent");
    };
    assert_eq!(claude.name(), "claude");
    assert_eq!(claude.program(), "claude-acp");
    assert_eq!(claude.arguments(), ["--stdio", "--no-memory"]);
    assert_eq!(claude.model(), Some("opus"));
    assert_eq!(claude.permission_mode(), Some("default"));
    assert_eq!(claude.environment_variables(), ["HOME", "PATH"]);
    let Some(AgentDescription::Model(local_small)) = shared_settings.agent("local-small") else {
        panic!("local-small is not a model agent");
    };
    assert_eq!(local_small.endpoint(), "http://localhost:11434");
    assert_eq!(local_small.model(), Some("small"));
    assert_eq!(local_small.key_variable(), Some("MODEL_KEY"));
    assert_eq!(
        shared_settings
            .agents()
            .map(AgentDescription::name)
            .collect::<Vec<_>>(),
        ["claude", "local-small"]
    );
    assert_eq!(
        candidate_names(shared_settings.roles(), "implement"),
        ["claude"]
    );
    let review = shared_settings.roles().role("review").unwrap();
    assert_eq!(review.name(), "review");
    assert_eq!(review.not_same_as(), Some("implement"));
    assert_eq!(
        candidate_names(shared_settings.roles(), "memory"),
        ["local-small"]
    );
    let demo = shared_settings.project("demo").unwrap();
    assert_eq!(demo.name(), "demo");
    assert_eq!(demo.path(), Path::new("/work/demo"));
    assert_eq!(shared_settings.projects().count(), 1);
}

#[test]
fn absent_shared_config_gives_the_default_data_directory_in_home() {
    let settings_on_disk = SettingsOnDisk::without_config_files();

    let shared_settings = settings_on_disk.load_shared().unwrap();

    assert_eq!(
        shared_settings.data_directory(),
        settings_on_disk.home_directory().join(".local/share/artel")
    );
    assert_eq!(shared_settings.agents().count(), 0);
    assert_eq!(shared_settings.projects().count(), 0);
    assert!(shared_settings.roles().role("implement").is_none());
}

#[test]
fn absent_project_config_gives_the_defaults_and_the_shared_roles() {
    let settings_on_disk =
        SettingsOnDisk::with_shared_config(&format!("{AGENTS}\n[roles]\nimplement = [\"claude\"]"));

    let project_settings = settings_on_disk.load_project().unwrap();

    assert_eq!(project_settings.gate_output_tail(), 200);
    assert_eq!(project_settings.decision_mode(), DecisionMode::Ask);
    assert!(project_settings.worktree_section().is_empty());
    assert_eq!(
        project_settings.roles(),
        settings_on_disk.load_shared().unwrap().roles()
    );
}

#[test]
fn project_config_sets_the_gate_output_tail_and_the_decision_mode() {
    let settings_on_disk = SettingsOnDisk::with_project_config(
        AGENTS,
        r#"
[gate]
output_tail = 50

[decisions]
mode = "ask"
"#,
    );

    let project_settings = settings_on_disk.load_project().unwrap();

    assert_eq!(project_settings.gate_output_tail(), 50);
    assert_eq!(project_settings.decision_mode(), DecisionMode::Ask);
}

#[test]
fn safety_section_names_the_environment_variables_of_the_project() {
    for (project_config, environment_variables) in [
        ("", Vec::new()),
        ("[safety]", Vec::new()),
        ("[safety]\nenv = []", Vec::new()),
        (
            "[safety]\nenv = [\"DATABASE_URL\", \"PATH\"]",
            vec!["DATABASE_URL", "PATH"],
        ),
    ] {
        let settings_on_disk = SettingsOnDisk::with_project_config(AGENTS, project_config);

        let project_settings = settings_on_disk.load_project().unwrap();

        assert_eq!(
            project_settings.environment_variables(),
            environment_variables,
            "{project_config:?}"
        );
    }
}

#[test]
fn safety_section_belongs_to_the_config_of_a_project() {
    let refusal = shared_refusal(&format!("{AGENTS}\n[safety]\nenv = [\"HOME\"]"));

    assert!(
        matches!(refusal, SettingsError::UnknownField { .. }),
        "{refusal}"
    );
    assert_names_field(&refusal, "safety");
}

#[test]
fn worktree_section_is_kept_whole_for_the_copy_crate() {
    let settings_on_disk = SettingsOnDisk::with_project_config(
        AGENTS,
        r#"
[worktree]
setup = ["make deps"]
share = ["node_modules"]
key_the_core_does_not_know = "the copy crate refuses it by name"
"#,
    );

    let project_settings = settings_on_disk.load_project().unwrap();

    let worktree_section = project_settings.worktree_section();
    assert_eq!(
        worktree_section.get("setup"),
        Some(&Value::Array(vec![Value::String("make deps".to_owned())]))
    );
    assert_eq!(
        worktree_section.get("share"),
        Some(&Value::Array(vec![Value::String(
            "node_modules".to_owned()
        )]))
    );
    assert!(worktree_section.contains_key("key_the_core_does_not_know"));
}

#[test]
fn worktree_key_of_a_later_stage_is_refused_before_the_section_is_handed_over() {
    let refusal = project_refusal(AGENTS, "[worktree]\nrun = \"make serve\"");

    assert!(
        matches!(refusal, SettingsError::LaterStageField { .. }),
        "{refusal}"
    );
    assert_names_field(&refusal, "worktree.run");
}

#[test]
fn commands_that_save_and_return_the_stack_are_read_apart_from_the_section_of_the_copies() {
    let settings_on_disk = SettingsOnDisk::with_project_config(
        AGENTS,
        r#"
[worktree]
setup = ["make deps"]
snapshot = ["make dump", "make dump-queue"]
restore = ["make load"]
"#,
    );

    let project_settings = settings_on_disk.load_project().unwrap();

    let commands = project_settings.stack_state_commands().unwrap();
    assert_eq!(commands.snapshot(), ["make dump", "make dump-queue"]);
    assert_eq!(commands.restore(), ["make load"]);
    let fields_of_the_copies: Vec<&String> = project_settings.worktree_section().keys().collect();
    assert_eq!(fields_of_the_copies, ["setup"]);
}

#[test]
fn project_without_commands_for_the_stack_or_with_empty_lists_has_none() {
    for project_config in [
        "",
        "[worktree]\nsetup = [\"make deps\"]",
        "[worktree]\nsnapshot = []",
        "[worktree]\nrestore = []",
        "[worktree]\nsnapshot = []\nrestore = []",
    ] {
        let settings_on_disk = SettingsOnDisk::with_project_config(AGENTS, project_config);

        let project_settings = settings_on_disk.load_project().unwrap();

        assert_eq!(
            project_settings.stack_state_commands(),
            None,
            "{project_config:?}"
        );
    }
}

#[test]
fn one_of_the_two_keys_of_the_stack_is_refused_with_the_name_of_the_missing_one() {
    for (project_config, field, missing) in [
        (
            "snapshot = [\"make dump\"]",
            "worktree.snapshot",
            "`restore`",
        ),
        (
            "snapshot = [\"make dump\"]\nrestore = []",
            "worktree.snapshot",
            "`restore`",
        ),
        (
            "restore = [\"make load\"]",
            "worktree.restore",
            "`snapshot`",
        ),
        (
            "snapshot = []\nrestore = [\"make load\"]",
            "worktree.restore",
            "`snapshot`",
        ),
    ] {
        let refusal = project_refusal(AGENTS, &format!("[worktree]\n{project_config}"));

        assert!(
            matches!(refusal, SettingsError::StackStateNeedsBothFields { .. }),
            "{refusal}"
        );
        assert_names_field(&refusal, field);
        let message = refusal.to_string();
        assert!(message.contains(&format!("needs {missing} ")), "{message}");
    }
}

#[test]
fn commands_of_the_stack_are_lists_even_when_there_is_only_one() {
    for (project_config, field) in [
        (
            "snapshot = \"make dump\"\nrestore = [\"make load\"]",
            "worktree.snapshot",
        ),
        (
            "snapshot = [\"make dump\"]\nrestore = \"make load\"",
            "worktree.restore",
        ),
        (
            "snapshot = [\"make dump\", 1]\nrestore = [\"make load\"]",
            "worktree.snapshot",
        ),
    ] {
        let refusal = project_refusal(AGENTS, &format!("[worktree]\n{project_config}"));

        let SettingsError::InvalidValue { expected, .. } = &refusal else {
            panic!("{refusal}");
        };
        assert_eq!(*expected, "a list of strings");
        assert_names_field(&refusal, field);
    }
}

#[test]
fn copies_stay_for_good_unless_the_project_gives_them_a_term() {
    for (project_config, days) in [
        ("", None),
        ("[worktree]", None),
        ("[worktree]\nsetup = [\"make deps\"]", None),
        ("[worktree]\nkeep_days = 1", Some(1)),
        ("[worktree]\nkeep_days = 30", Some(30)),
    ] {
        let settings_on_disk = SettingsOnDisk::with_project_config(AGENTS, project_config);

        let project_settings = settings_on_disk.load_project().unwrap();

        assert_eq!(
            project_settings.copy_term().map(CopyTerm::days),
            days,
            "{project_config:?}"
        );
        assert!(
            !project_settings
                .worktree_section()
                .contains_key("keep_days")
        );
    }
}

#[test]
fn term_of_a_copy_that_is_not_a_whole_number_of_days_from_one_is_refused_with_the_way_out() {
    for keep_days in ["0", "-1", "\"7\"", "1.5", "true"] {
        let refusal = project_refusal(AGENTS, &format!("[worktree]\nkeep_days = {keep_days}"));

        assert!(
            matches!(refusal, SettingsError::InvalidValue { .. }),
            "{keep_days}: {refusal}"
        );
        assert_names_field(&refusal, "worktree.keep_days");
        assert!(
            refusal.to_string().ends_with(
                "must be a whole number of days from 1; \
                 without the key a working copy stays until a human removes it"
            ),
            "{refusal}"
        );
    }
}

#[test]
fn term_of_a_copy_is_counted_in_whole_days_and_never_ends_beyond_the_calendar() {
    let closed_at: Timestamp = "2026-12-27T18:45:00Z".parse().unwrap();
    for (keep_days, end) in [
        ("1", Some("2026-12-28T18:45:00Z")),
        ("7", Some("2027-01-03T18:45:00Z")),
        ("4000000", None),
        ("9223372036854775807", None),
    ] {
        let settings_on_disk = SettingsOnDisk::with_project_config(
            AGENTS,
            &format!("[worktree]\nkeep_days = {keep_days}"),
        );

        let term = settings_on_disk
            .load_project()
            .unwrap()
            .copy_term()
            .unwrap();

        assert_eq!(
            term.end_after(closed_at),
            end.map(|end| end.parse().unwrap()),
            "{keep_days}"
        );
    }
}

#[test]
fn project_role_replaces_the_shared_role_whole() {
    let settings_on_disk = SettingsOnDisk::with_project_config(
        &format!(
            r#"{AGENTS}
[roles]
implement = ["claude", "codex"]
review = {{ candidates = ["codex"], not_same_as = "implement" }}
"#
        ),
        r#"
[roles]
review = ["claude"]
scout = ["codex"]
"#,
    );

    let project_settings = settings_on_disk.load_project().unwrap();

    let roles = project_settings.roles();
    assert_eq!(candidate_names(roles, "review"), ["claude"]);
    assert_eq!(roles.role("review").unwrap().not_same_as(), None);
    assert_eq!(candidate_names(roles, "implement"), ["claude", "codex"]);
    assert_eq!(candidate_names(roles, "scout"), ["codex"]);
    let shared_settings = settings_on_disk.load_shared().unwrap();
    assert_eq!(
        candidate_names(shared_settings.roles(), "review"),
        ["codex"]
    );
    assert!(shared_settings.roles().role("scout").is_none());
}

#[test]
fn project_role_may_exclude_the_agent_of_a_shared_role() {
    let settings_on_disk = SettingsOnDisk::with_project_config(
        &format!("{AGENTS}\n[roles]\nimplement = [\"claude\"]"),
        "[roles]\nreview = { candidates = [\"codex\"], not_same_as = \"implement\" }",
    );

    let project_settings = settings_on_disk.load_project().unwrap();

    assert_eq!(
        project_settings
            .roles()
            .role("review")
            .unwrap()
            .not_same_as(),
        Some("implement")
    );
}

#[test]
fn unknown_field_of_the_shared_config_is_refused_by_name() {
    for (shared_config, field) in [
        ("colour = \"red\"", "colour"),
        (
            "[agents.claude]\nkind = \"acp\"\ncommand = [\"claude-acp\"]\ncolour = \"red\"",
            "agents.claude.colour",
        ),
        (
            &format!(
                "{AGENTS}\n[roles]\nreview = {{ candidates = [\"claude\"], colour = \"red\" }}"
            ),
            "roles.review.colour",
        ),
        (
            "[projects.demo]\npath = \"/work/demo\"\ncolour = \"red\"",
            "projects.demo.colour",
        ),
    ] {
        let refusal = shared_refusal(shared_config);

        assert!(
            matches!(refusal, SettingsError::UnknownField { .. }),
            "{refusal}"
        );
        assert_names_field(&refusal, field);
    }
}

#[test]
fn unknown_field_of_the_project_config_is_refused_by_name() {
    for (project_config, field) in [
        ("colour = \"red\"", "colour"),
        ("[gate]\ncolour = \"red\"", "gate.colour"),
        ("[decisions]\ncolour = \"red\"", "decisions.colour"),
        ("[safety]\ncolour = \"red\"", "safety.colour"),
        (
            "[agents.claude]\nkind = \"acp\"\ncommand = [\"claude-acp\"]",
            "agents",
        ),
    ] {
        let refusal = project_refusal(AGENTS, project_config);

        assert!(
            matches!(refusal, SettingsError::UnknownField { .. }),
            "{refusal}"
        );
        assert_names_field(&refusal, field);
    }
}

#[test]
fn agent_needs_one_of_the_two_kinds() {
    let without_kind = shared_refusal("[agents.claude]\ncommand = [\"claude-acp\"]");
    let of_unknown_kind = shared_refusal("[agents.claude]\nkind = \"robot\"");

    assert!(
        matches!(without_kind, SettingsError::MissingField { .. }),
        "{without_kind}"
    );
    assert_names_field(&without_kind, "agents.claude.kind");
    assert!(
        matches!(of_unknown_kind, SettingsError::InvalidValue { .. }),
        "{of_unknown_kind}"
    );
    assert_names_field(&of_unknown_kind, "agents.claude.kind");
}

#[test]
fn acp_agent_without_a_command_is_refused() {
    let without_command = shared_refusal("[agents.claude]\nkind = \"acp\"");
    let with_empty_command = shared_refusal("[agents.claude]\nkind = \"acp\"\ncommand = []");

    assert!(
        matches!(without_command, SettingsError::MissingField { .. }),
        "{without_command}"
    );
    assert_names_field(&without_command, "agents.claude.command");
    assert!(
        matches!(with_empty_command, SettingsError::InvalidValue { .. }),
        "{with_empty_command}"
    );
    assert_names_field(&with_empty_command, "agents.claude.command");
}

#[test]
fn model_agent_without_an_endpoint_is_refused() {
    let refusal = shared_refusal("[agents.local-small]\nkind = \"model\"\nmodel = \"small\"");

    assert!(
        matches!(refusal, SettingsError::MissingField { .. }),
        "{refusal}"
    );
    assert_names_field(&refusal, "agents.local-small.endpoint");
}

#[test]
fn field_of_the_other_agent_kind_is_refused() {
    let acp_with_endpoint = shared_refusal(
        "[agents.claude]\nkind = \"acp\"\ncommand = [\"claude-acp\"]\nendpoint = \"http://localhost\"",
    );
    let model_with_command = shared_refusal(
        "[agents.local-small]\nkind = \"model\"\nendpoint = \"http://localhost\"\ncommand = [\"ollama\"]",
    );

    assert!(
        matches!(
            acp_with_endpoint,
            SettingsError::FieldOfAnotherAgentKind { kind: "acp", .. }
        ),
        "{acp_with_endpoint}"
    );
    assert_names_field(&acp_with_endpoint, "agents.claude.endpoint");
    assert!(
        matches!(
            model_with_command,
            SettingsError::FieldOfAnotherAgentKind { kind: "model", .. }
        ),
        "{model_with_command}"
    );
    assert_names_field(&model_with_command, "agents.local-small.command");
    let model_with_permission_mode = shared_refusal(
        "[agents.local-small]\nkind = \"model\"\nendpoint = \"http://localhost\"\npermission_mode = \"default\"",
    );
    assert!(
        matches!(
            model_with_permission_mode,
            SettingsError::FieldOfAnotherAgentKind { kind: "model", .. }
        ),
        "{model_with_permission_mode}"
    );
    assert_names_field(
        &model_with_permission_mode,
        "agents.local-small.permission_mode",
    );
}

fn refusals_of_the_environment_variable(variable: &str) -> [(&'static str, SettingsError); 2] {
    let list = format!("env = [\"HOME\", {variable:?}]");
    [
        (
            "agents.claude.env",
            shared_refusal(&format!(
                "[agents.claude]\nkind = \"acp\"\ncommand = [\"claude-acp\"]\n{list}"
            )),
        ),
        (
            "safety.env",
            project_refusal(AGENTS, &format!("[safety]\n{list}")),
        ),
    ]
}

#[test]
fn environment_of_an_agent_and_of_a_project_cannot_name_the_variables_of_the_harness() {
    for reserved_variable in [
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_KEY_0",
        "GIT_CONFIG_VALUE_0",
        "ARTEL_AGENT",
        "ARTEL_STACK_STATE",
    ] {
        for (field, refusal) in refusals_of_the_environment_variable(reserved_variable) {
            let SettingsError::ReservedEnvironmentVariable { variable, .. } = &refusal else {
                panic!("{refusal}");
            };
            assert_eq!(variable, reserved_variable);
            assert_names_field(&refusal, field);
        }
    }
}

#[test]
fn environment_of_an_agent_and_of_a_project_lists_names_without_values() {
    for variable in ["", "  ", "A=b", "=b"] {
        for (field, refusal) in refusals_of_the_environment_variable(variable) {
            assert!(
                matches!(refusal, SettingsError::InvalidValue { .. }),
                "{variable:?}: {refusal}"
            );
            assert_names_field(&refusal, field);
            let message = refusal.to_string();
            assert!(message.contains("names without values"), "{message}");
        }
    }
}

#[test]
fn role_without_candidates_is_refused() {
    let as_a_list = shared_refusal(&format!("{AGENTS}\n[roles]\nimplement = []"));
    let as_a_table = shared_refusal(&format!(
        "{AGENTS}\n[roles]\nreview = {{ candidates = [] }}"
    ));
    let without_the_list = shared_refusal(&format!(
        "{AGENTS}\n[roles]\nimplement = [\"claude\"]\nreview = {{ not_same_as = \"implement\" }}"
    ));

    assert!(
        matches!(as_a_list, SettingsError::RoleWithoutCandidates { .. }),
        "{as_a_list}"
    );
    assert_names_field(&as_a_list, "roles.implement");
    assert!(
        matches!(as_a_table, SettingsError::RoleWithoutCandidates { .. }),
        "{as_a_table}"
    );
    assert_names_field(&as_a_table, "roles.review.candidates");
    assert!(
        matches!(without_the_list, SettingsError::MissingField { .. }),
        "{without_the_list}"
    );
    assert_names_field(&without_the_list, "roles.review.candidates");
}

#[test]
fn candidate_that_is_not_among_the_agents_is_refused() {
    let in_the_shared_config = shared_refusal(&format!(
        "{AGENTS}\n[roles]\nimplement = [\"claude\", \"ghost\"]"
    ));
    let in_the_project_config = project_refusal(AGENTS, "[roles]\nreview = [\"ghost\"]");

    for (refusal, field) in [
        (in_the_shared_config, "roles.implement"),
        (in_the_project_config, "roles.review"),
    ] {
        let SettingsError::UnknownAgent { agent, .. } = &refusal else {
            panic!("{refusal}");
        };
        assert_eq!(agent, "ghost");
        assert_names_field(&refusal, field);
    }
}

#[test]
fn not_same_as_naming_a_role_that_does_not_exist_is_refused() {
    let in_the_shared_config = shared_refusal(&format!(
        "{AGENTS}\n[roles]\nreview = {{ candidates = [\"codex\"], not_same_as = \"implement\" }}"
    ));
    let in_the_project_config = project_refusal(
        AGENTS,
        "[roles]\nreview = { candidates = [\"codex\"], not_same_as = \"implement\" }",
    );

    for refusal in [in_the_shared_config, in_the_project_config] {
        let SettingsError::UnknownRole { role, .. } = &refusal else {
            panic!("{refusal}");
        };
        assert_eq!(role, "implement");
        assert_names_field(&refusal, "roles.review.not_same_as");
    }
}

#[test]
fn paths_of_the_shared_config_must_be_absolute() {
    let relative_data_directory = shared_refusal("data_dir = \"artel-data\"");
    let relative_project_path = shared_refusal("[projects.demo]\npath = \"work/demo\"");
    let project_without_path = shared_refusal("[projects.demo]");

    assert!(
        matches!(relative_data_directory, SettingsError::InvalidValue { .. }),
        "{relative_data_directory}"
    );
    assert_names_field(&relative_data_directory, "data_dir");
    assert!(
        matches!(relative_project_path, SettingsError::InvalidValue { .. }),
        "{relative_project_path}"
    );
    assert_names_field(&relative_project_path, "projects.demo.path");
    assert!(
        matches!(project_without_path, SettingsError::MissingField { .. }),
        "{project_without_path}"
    );
    assert_names_field(&project_without_path, "projects.demo.path");
}

#[test]
fn value_of_another_type_is_refused_by_field_name() {
    for (shared_config, field) in [
        ("agents = \"claude\"", "agents"),
        ("[agents]\nclaude = \"acp\"", "agents.claude"),
        (
            "[agents.claude]\nkind = \"acp\"\ncommand = \"claude-acp\"",
            "agents.claude.command",
        ),
        (
            "[agents.claude]\nkind = \"acp\"\ncommand = [\"claude-acp\"]\nenv = [\"HOME\", 1]",
            "agents.claude.env",
        ),
        ("[roles]\nimplement = \"claude\"", "roles.implement"),
    ] {
        let refusal = shared_refusal(shared_config);

        assert!(
            matches!(refusal, SettingsError::InvalidValue { .. }),
            "{refusal}"
        );
        assert_names_field(&refusal, field);
    }
}

#[test]
fn gate_output_tail_must_be_a_count_of_lines() {
    for project_config in ["[gate]\noutput_tail = -1", "[gate]\noutput_tail = \"many\""] {
        let refusal = project_refusal(AGENTS, project_config);

        assert!(
            matches!(refusal, SettingsError::InvalidValue { .. }),
            "{refusal}"
        );
        assert_names_field(&refusal, "gate.output_tail");
    }
}

#[test]
fn protected_path_that_cannot_lie_in_the_repository_is_refused() {
    for protect in [
        "\"tests/**\"",
        "[7]",
        "[\"\"]",
        "[\"  \"]",
        "[\"tests/**\", \"/etc/hosts\"]",
        "[\"..\"]",
        "[\"tests/../../other\"]",
        "[\":!tests/**\"]",
    ] {
        let refusal = project_refusal(AGENTS, &format!("[gate]\nprotect = {protect}"));

        assert!(
            matches!(refusal, SettingsError::InvalidValue { .. }),
            "{protect}: {refusal}"
        );
        assert_names_field(&refusal, "gate.protect");
    }
}

#[test]
fn count_that_is_not_a_command_is_refused() {
    for count in ["7", "[\"make count\"]", "\"\"", "\"  \""] {
        let refusal = project_refusal(AGENTS, &format!("[gate]\ncount = {count}"));

        assert!(
            matches!(refusal, SettingsError::InvalidValue { .. }),
            "{count}: {refusal}"
        );
        assert_names_field(&refusal, "gate.count");
    }
}

#[test]
fn decision_mode_outside_the_known_ones_is_refused() {
    let refusal = project_refusal(AGENTS, "[decisions]\nmode = \"sometimes\"");

    assert!(
        matches!(refusal, SettingsError::InvalidValue { .. }),
        "{refusal}"
    );
    assert_names_field(&refusal, "decisions.mode");
}

#[test]
fn config_that_is_not_toml_is_refused_with_the_file_name() {
    let settings_on_disk = SettingsOnDisk::with_shared_config("data_dir = ");

    let refusal = settings_on_disk.load_shared().unwrap_err();

    let SettingsError::Syntax { file, .. } = &refusal else {
        panic!("{refusal}");
    };
    assert_eq!(*file, settings_on_disk.shared_config_file());
}
