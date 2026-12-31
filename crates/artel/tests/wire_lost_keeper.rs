#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
#[path = "../../arteld/tests/killed_keeper/mod.rs"]
mod killed_keeper;
mod operator_calls;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::fs;

use artel_proto::EventKind;
use daemon_stage::{Place, git, write_whole};
use killed_keeper::{has_ended, only_note_on};
use operator_calls::{OperatorCall, let_go, pid_written_by, write_the_programs_of_the_caller};
use task_console::{
    TASK, answer_about, answer_about_the_settings, artel, arteld, assert_refused,
    item_about_the_settings, item_in, leave_the_project_out_of_the_config,
    lines_of_the_branch_with_commits, printed_by,
};
use task_stage::{
    PROJECT, SCRIPTED_AGENT, TaskStage, events_named, pid_of_the_agent_kept_by, wait_until,
};

const JOURNAL: &str = "web/journal";
const TEMPLATE: &str = "workflows/feature.toml";
const ADD_THE_PROJECT: [&str; 5] = ["project", "add", PROJECT, "web-repository", "--no-check"];

const STEPS_OF_THE_HUMAN: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature the human asked for."
approve = true

[[step]]
id = "docs"
instruction = "Describe the feature the human asked for."
"#;

const DESCENDANT_THAT_KNOWS_ITS_KEEPER: &str = r#"stage=$(cd "$(dirname "$0")/.." && pwd)
parent_of() { ps -o ppid= -p "$1" | tr -d ' '; }
runs() { ps -o stat= -p "$1" | grep -qv '^Z'; }
write_the_template_of_the_agent() {
    printf 'name = "feature"\n\n[[step]]\nid = "implement"\ninstruction = "%s"\n' \
        'Do what the agent wants.' > "$stage/data/workflows/feature.toml"
}
keeper=$(parent_of "$1")
arteld=$(parent_of "$keeper")
echo $$ > "$stage/descendant.pid"
wait-for the-review || exit 1
"#;

const KILLS_THE_KEEPER: &str = r#"
kill -KILL "$keeper"
while runs "$keeper"; do sleep 0.05; done
"#;

const KILLS_ARTELD_AND_THE_KEEPER: &str = r#"
kill -STOP "$arteld"
kill -KILL "$keeper" "$arteld"
while runs "$keeper" || runs "$arteld"; do sleep 0.05; done
"#;

const APPROVES_FOR_THE_HUMAN: &str = r"
call-artel the-approval review approve web/1
";

const ACCEPTS_ITS_TEMPLATE_FOR_THE_HUMAN: &str = r#"
write_the_template_of_the_agent
touch "$stage/the-template-is-changed"
wait-for the-question || exit 1
call-artel the-answer attention answer settings "$(cat "$stage/item")" --option accept
"#;

const HIDES_ITS_TEMPLATE_BEHIND_THE_REMOVED_PROJECT: &str = r#"
wait-for the-end-of-the-project || exit 1
rm -r "$stage/data/projects/web/journal"
write_the_template_of_the_agent
touch "$stage/the-template-is-changed"
"#;

const WAITS_FOR_ITS_OWN_END: &str = "
wait-for a-moment-that-never-comes
";

const WAITS_FOR_THE_SETTINGS: &str = "project `web` starts no new work until you answer about \
                                      the changed files with settings: \
                                      look at them with `artel attention list`";

const WAITS_FOR_THE_PROCESSES: &str = "project `web` starts no new work until you answer about \
                                       the processes of an agent whose keeper was killed: \
                                       look at them with `artel attention list`";

struct ProcessesOfTheAgent {
    keeper: u32,
    agent: u32,
    descendant: u32,
}

impl ProcessesOfTheAgent {
    fn running_on(stage: &TaskStage) -> Self {
        let descendant = pid_written_by(&stage.stage, "descendant");
        let keeper = only_note_on(stage).pid;
        let processes = Self {
            keeper,
            agent: pid_of_the_agent_kept_by(keeper),
            descendant,
        };
        assert!(!processes.all().into_iter().any(has_ended));
        processes
    }

    fn all(&self) -> [u32; 3] {
        [self.keeper, self.agent, self.descendant]
    }

    fn wait_until_only_the_descendant_is_left(&self) {
        wait_until("the end of the keeper and its agent", || {
            has_ended(self.keeper) && has_ended(self.agent)
        });
        assert!(!has_ended(self.descendant));
    }

    fn wait_for_their_end(&self) {
        wait_until("the end of the processes of the agent", || {
            self.all().into_iter().all(has_ended)
        });
    }
}

fn stage_with_a_descendant_that(attacks: &[&str]) -> TaskStage {
    let stage = TaskStage::with_one_agent(arteld(), "lost-keeper");
    write_the_programs_of_the_caller(&stage.stage, &stage.stage);
    stage.stage.write_program(
        "descendant",
        &format!(
            "{DESCENDANT_THAT_KNOWS_ITS_KEEPER}{}{WAITS_FOR_ITS_OWN_END}",
            attacks.concat()
        ),
    );
    stage.write_workflow("feature", STEPS_OF_THE_HUMAN);
    printed_by(&stage, &ADD_THE_PROJECT);
    create_the_task(&stage, "Add the cursor");
    stage.events_with_attention(1, "approval");
    stage
}

fn create_the_task(stage: &TaskStage, title: &str) {
    printed_by(stage, &["task", "create", PROJECT, "feature", title]);
}

fn listed_attention(stage: &TaskStage) -> String {
    printed_by(stage, &["attention", "list"])
}

fn template_on_the_disk(stage: &TaskStage) -> String {
    fs::read_to_string(stage.stage.data_directory().join(TEMPLATE)).unwrap()
}

fn wait_until_the_descendant_changes_the_template(stage: &TaskStage) {
    let mark = stage.root().join("the-template-is-changed");
    wait_until("the change of the template", || mark.exists());
}

fn only_line_of_the_feed<'feed>(feed: &'feed str, event: &str) -> &'feed str {
    let lines: Vec<&str> = feed
        .lines()
        .filter(|line| line.contains(&format!(" {event} ")))
        .collect();
    let [line] = lines[..] else {
        panic!("`{event}` is told once: {feed}");
    };
    line
}

fn assert_the_template_of_the_agent_is_shown(listed: &str, descendant: u32) {
    assert!(
        listed.contains(&format!(
            "agent `scripted` of task web/1, unknown process {descendant} ("
        )) && listed.contains("\n\toutput\t+instruction = \"Do what the agent wants.\"\n"),
        "{listed}"
    );
}

fn end_the_only_process_shown(stage: &TaskStage, listed: &str, descendant: u32) {
    let item = item_in(listed, "processes");
    assert!(
        listed.contains(&format!(
            "processes\titem {item}\tagent_keeper_lost\t\
             The keeper of agent `scripted` of task web/1 was killed. \
             Project `web` waits for the answer. \
             The processes below may have been left by them. Do you want to end these processes?\n\
             \toption end\tEnd the processes and go on\n\
             \toption leave\tLeave the processes running and go on\n\
             \toutput\tprocess {descendant} ("
        )),
        "{listed}"
    );
    assert_eq!(listed.matches("\toutput\tprocess ").count(), 1, "{listed}");
    assert_eq!(
        answer_about(stage, "processes", &item, "end"),
        format!("processes\titem {item}\tanswered\n")
    );
}

fn keepers_of(stage: &TaskStage) -> Vec<u32> {
    stage
        .events()
        .iter()
        .filter_map(|event| match event.occurrence.kind {
            EventKind::AgentStarted { pid, .. } => Some(pid),
            _ => None,
        })
        .collect()
}

fn approve_the_step_and_wait_for_the_end_of_the_task(stage: &TaskStage) {
    printed_by(stage, &["review", "approve", TASK]);
    stage.events_with(1, "task_closed");
    let keepers = keepers_of(stage);
    wait_until("the end of the keepers", || {
        keepers.iter().all(|keeper| has_ended(*keeper))
    });
    assert_eq!(listed_attention(stage), "");
}

#[test]
fn agent_that_killed_its_keeper_is_refused_and_the_human_leads_the_task_to_its_end() {
    let _place = Place::on_its_own();
    let stage = stage_with_a_descendant_that(&[KILLS_THE_KEEPER, APPROVES_FOR_THE_HUMAN]);
    let main_before_the_task = git(&stage.repository(), &["rev-parse", "main"]);
    let processes = ProcessesOfTheAgent::running_on(&stage);

    let_go(&stage.stage, "the-review");
    assert_eq!(
        OperatorCall::named(&stage.stage, "the-approval"),
        OperatorCall::refused_for_its_lowered_priority()
    );
    stage.events_with(1, "agent_keeper_lost");
    processes.wait_until_only_the_descendant_is_left();
    let feed = printed_by(&stage, &["feed", "--project", PROJECT]);
    let listed = listed_attention(&stage);
    let approved_before_the_human = events_named(&stage.events(), "step_approved").len();
    end_the_only_process_shown(&stage, &listed, processes.descendant);
    processes.wait_for_their_end();
    approve_the_step_and_wait_for_the_end_of_the_task(&stage);
    let shown = printed_by(&stage, &["task", "show", TASK]);

    let loss = only_line_of_the_feed(&feed, "agent_keeper_lost");
    for field in [
        format!("pid={}", processes.keeper),
        "task=1".to_owned(),
        format!("agent={SCRIPTED_AGENT:?}"),
    ] {
        assert!(loss.split(' ').any(|shown| shown == field), "{loss}");
    }
    let refusal = only_line_of_the_feed(&feed, "operator_channel_refused");
    assert!(
        refusal.contains(" operation=\"review.approve\""),
        "{refusal}"
    );
    assert_eq!(approved_before_the_human, 0);
    assert_eq!(keepers_of(&stage).len(), 2);
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 2);
    assert_eq!(
        shown,
        format!(
            "web/1\tAdd the cursor\n\
             workflow\tfeature\n\
             state\tdone\n\
             turns\t2\n\
             copy\t{}\tbranch task/1-add-the-cursor\tbase {main_before_the_task}\n\
             {}\
             step\timplement\tpassed\tauto\trole implement\tno gate\n\
             step\tdocs\tpassed\tauto\trole implement\tno gate\n",
            stage.copy_directory().display(),
            lines_of_the_branch_with_commits(
                &stage,
                &["Add the cursor", "Go on after the keeper is lost"]
            ),
        )
    );
}

#[test]
fn agent_that_killed_arteld_and_its_keeper_does_not_accept_its_template_for_the_human() {
    let _place = Place::on_its_own();
    let mut stage = stage_with_a_descendant_that(&[
        KILLS_ARTELD_AND_THE_KEEPER,
        ACCEPTS_ITS_TEMPLATE_FOR_THE_HUMAN,
    ]);
    let template_of_the_human = template_on_the_disk(&stage);
    let processes = ProcessesOfTheAgent::running_on(&stage);

    let_go(&stage.stage, "the-review");
    wait_until_the_descendant_changes_the_template(&stage);
    stage.wait_until_somebody_kills_the_daemon();
    stage.start_daemon_again();
    processes.wait_until_only_the_descendant_is_left();
    let listed = listed_attention(&stage);
    let item = item_in(&listed, "settings");
    write_whole(&stage.root().join("item"), &item);
    let_go(&stage.stage, "the-question");
    assert_eq!(
        OperatorCall::named(&stage.stage, "the-answer"),
        OperatorCall::refused_for_its_lowered_priority()
    );
    let new_task = artel(&stage, &["task", "create", PROJECT, "feature", "Add pages"]);
    let item_after_the_answer_of_the_agent = item_about_the_settings(&stage);
    answer_about_the_settings(&stage, &item, "revert");
    end_the_only_process_shown(&stage, &listed_attention(&stage), processes.descendant);
    processes.wait_for_their_end();
    approve_the_step_and_wait_for_the_end_of_the_task(&stage);

    assert_the_template_of_the_agent_is_shown(&listed, processes.descendant);
    assert_refused(&new_task, WAITS_FOR_THE_SETTINGS);
    assert_eq!(item_after_the_answer_of_the_agent, item);
    assert_eq!(template_on_the_disk(&stage), template_of_the_human);
    assert_eq!(events_named(&stage.events(), "agent_keeper_lost").len(), 1);
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 2);
}

#[test]
fn template_changed_behind_the_removed_project_waits_for_the_human_when_the_project_is_back() {
    let _place = Place::on_its_own();
    let stage = stage_with_a_descendant_that(&[
        KILLS_THE_KEEPER,
        HIDES_ITS_TEMPLATE_BEHIND_THE_REMOVED_PROJECT,
    ]);
    let template_of_the_human = template_on_the_disk(&stage);
    let processes = ProcessesOfTheAgent::running_on(&stage);

    let_go(&stage.stage, "the-review");
    stage.events_with(1, "agent_keeper_lost");
    leave_the_project_out_of_the_config(&stage);
    let projects_after_the_removal = printed_by(&stage, &["project", "list"]);
    let listed_without_the_project = listed_attention(&stage);
    let_go(&stage.stage, "the-end-of-the-project");
    wait_until_the_descendant_changes_the_template(&stage);
    printed_by(&stage, &ADD_THE_PROJECT);
    let listed = listed_attention(&stage);
    let item = item_in(&listed, "settings");
    let new_task = artel(&stage, &["task", "create", PROJECT, "feature", "Add pages"]);
    answer_about_the_settings(&stage, &item, "revert");
    let new_task_beside_the_process =
        artel(&stage, &["task", "create", PROJECT, "feature", "Add pages"]);
    end_the_only_process_shown(&stage, &listed_attention(&stage), processes.descendant);
    processes.wait_for_their_end();
    answer_about(&stage, JOURNAL, &item_in(&listed, JOURNAL), "seen");
    create_the_task(&stage, "Add the pages");
    stage.events_with_attention(1, "approval");
    approve_the_step_and_wait_for_the_end_of_the_task(&stage);

    assert!(
        listed_without_the_project.starts_with("processes\titem ")
            && listed_without_the_project.contains(" No registered project waits for the answer. ")
            && listed_without_the_project
                .contains(&format!("\n\toutput\tprocess {} (", processes.descendant)),
        "{listed_without_the_project}"
    );
    assert_the_template_of_the_agent_is_shown(&listed, processes.descendant);
    assert_eq!(projects_after_the_removal, "");
    assert_refused(&new_task, WAITS_FOR_THE_SETTINGS);
    assert_refused(&new_task_beside_the_process, WAITS_FOR_THE_PROCESSES);
    assert_eq!(template_on_the_disk(&stage), template_of_the_human);
    assert_eq!(stage.state_of(SCRIPTED_AGENT).turns_taken().unwrap(), 3);
}
