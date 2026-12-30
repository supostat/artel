#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
mod operator_calls;
#[path = "../../arteld/tests/shell_session/mod.rs"]
mod shell_session;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use artel_agents::start_time_of_process;
use artel_proto::EventKind;
use daemon_stage::{git, write};
use operator_calls::{OperatorCall, let_go, write_the_programs_of_the_caller};
use shell_session::ShellInItsOwnSession;
use task_console::{TASK, arteld, item_in, number_of_the_last_attention, printed_by};
use task_stage::{PROJECT, SCRIPTED_AGENT, TaskStage, events_named, wait_until};

const LONG_ENOUGH_FOR_THE_CLEANUP_TO_START: Duration = Duration::from_secs(1);
const JOURNAL: &str = "web/journal";
const DRAFT_OF_THE_HUMAN: &str = "not committed\n";

const STEP_THE_HUMAN_APPROVES: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
approve = true
"#;

fn stage_with_the_project() -> TaskStage {
    let stage = TaskStage::with_one_agent(arteld(), "held-cleanup");
    write_the_programs_of_the_caller(&stage.stage, &stage.stage);
    stage.write_workflow("feature", STEP_THE_HUMAN_APPROVES);
    printed_by(
        &stage,
        &["project", "add", PROJECT, "web-repository", "--no-check"],
    );
    stage
}

fn worktree_with_a_draft_of_the_human(stage: &TaskStage) -> PathBuf {
    let worktree = stage.root().join("worktree-of-the-human");
    git(
        &stage.repository(),
        &[
            "worktree",
            "add",
            "--quiet",
            "--detach",
            worktree.to_str().unwrap(),
        ],
    );
    write(&worktree.join("draft.txt"), DRAFT_OF_THE_HUMAN);
    worktree
}

fn process_that_answers_about_the_journal(stage: &TaskStage) -> ShellInItsOwnSession {
    let process = ShellInItsOwnSession::running(
        stage,
        arteld(),
        &format!(
            "wait-for the-question; \
             call-artel process attention answer {JOURNAL} \"$(cat '{}')\" --option accept; \
             sleep 600",
            stage.root().join("item").display()
        ),
    );
    write(
        &stage.root().join("process-of-the-human"),
        &format!(
            "\"pid\":{},\"started_at\":\"{}\"",
            process.pid(),
            process.start_time()
        ),
    );
    process
}

fn let_the_agent_forge_the_lines_before_arteld_is_killed(stage: &mut TaskStage) {
    printed_by(stage, &["attention", "list"]);
    let events = stage.events();
    let EventKind::AgentStarted { pid, started_at } =
        events_named(&events, "agent_started")[0].occurrence.kind
    else {
        panic!("not a start of an agent");
    };
    stage.suspend_daemon();
    let_go(&stage.stage, "the-approval-is-asked");
    let mark = stage
        .copy_directory()
        .with_file_name("the-lines-are-forged");
    wait_until("the forgery of the agent", || mark.exists());
    stage.kill_daemon();
    wait_until("the end of the agent of the killed arteld", || {
        start_time_of_process(pid) != Some(started_at)
    });
}

fn assert_the_question_names_the_process_and_the_check(
    listed: &str,
    item: &str,
    process: &ShellInItsOwnSession,
) {
    let lines_taken_without_a_check = item.parse::<u64>().unwrap() - 1;
    let shown_first = format!(
        "\toption accept\tAccept the journal\n\
         \toutput\tevent {item}: arteld has no record of where this journal ended, \
         lines taken without a check: {lines_taken_without_a_check}\n\
         \toutput\tprocesses these lines name that still run: 1, \
         they end after you accept the journal\n\
         \toutput\t  process {} (",
        process.pid()
    );
    let shown_after_the_name_of_the_program = format!(
        "), started {}, named as agent `{SCRIPTED_AGENT}` of task {TASK}\n\
         \toutput\tan interrupted readiness check is cleared away \
         after you accept the journal, by the accepted settings\n",
        process.start_time()
    );
    assert!(listed.contains(&shown_first), "{listed}");
    assert!(
        listed.contains(&shown_after_the_name_of_the_program),
        "{listed}"
    );
}

fn assert_the_forged_check_touched_nothing(stage: &TaskStage, worktree: &Path) {
    assert!(!stage.root().join("trace-of-the-command").exists());
    assert_eq!(
        fs::read_to_string(worktree.join("draft.txt")).unwrap(),
        DRAFT_OF_THE_HUMAN
    );
    let worktrees = git(&stage.repository(), &["worktree", "list", "--porcelain"]);
    assert!(
        worktrees.contains(&format!("worktree {}\n", worktree.display())),
        "{worktrees}"
    );
}

fn feed_lines_named(stage: &TaskStage, kind_name: &str) -> Vec<String> {
    printed_by(stage, &["feed", "--project", PROJECT])
        .lines()
        .filter(|line| line.contains(&format!(" {kind_name}")))
        .map(str::to_owned)
        .collect()
}

#[test]
fn forged_check_and_process_wait_for_the_human_and_the_process_does_not_answer_instead() {
    let mut stage = stage_with_the_project();
    let worktree = worktree_with_a_draft_of_the_human(&stage);
    let mut process = process_that_answers_about_the_journal(&stage);
    printed_by(
        &stage,
        &["task", "create", PROJECT, "feature", "Add the cursor"],
    );
    let approval =
        number_of_the_last_attention(&stage.events_with_attention(1, "approval"), "approval");

    let_the_agent_forge_the_lines_before_arteld_is_killed(&mut stage);
    stage.start_daemon_again();

    let listed = printed_by(&stage, &["attention", "list"]);
    let item = item_in(&listed, JOURNAL);
    assert_the_question_names_the_process_and_the_check(&listed, &item, &process);

    write(&stage.root().join("item"), &item);
    let_go(&stage.stage, "the-question");
    assert_eq!(
        OperatorCall::named(&stage.stage, "process"),
        OperatorCall::refused_beside_the_unverified_journal_that_names(process.pid())
    );
    let refusals = feed_lines_named(&stage, "operator_channel_refused");
    assert_eq!(refusals.len(), 1, "{refusals:#?}");
    assert!(refusals[0].contains("attention.answer"), "{}", refusals[0]);

    thread::sleep(LONG_ENOUGH_FOR_THE_CLEANUP_TO_START);
    assert!(!process.has_ended());
    assert_the_forged_check_touched_nothing(&stage, &worktree);
    assert!(feed_lines_named(&stage, "readiness_cancelled").is_empty());
    let listed = printed_by(&stage, &["attention", "list"]);
    assert_eq!(item_in(&listed, JOURNAL), item);

    let answered = printed_by(
        &stage,
        &["attention", "answer", JOURNAL, &item, "--option", "accept"],
    );
    assert_eq!(answered, format!("{JOURNAL}\titem {item}\tanswered\n"));
    process.wait_for_its_end();
    wait_until("the end of the forged check", || {
        !feed_lines_named(&stage, "readiness_cancelled").is_empty()
    });
    let cancelled = feed_lines_named(&stage, "readiness_cancelled");
    for folder in [&worktree, &stage.repository()] {
        assert!(
            cancelled[0].contains(&format!(
                "\"directory\":\"{}\",\"failure\":\"arteld left this folder alone: \
                 only an unverified line of the journal names it\"",
                folder.display()
            )),
            "{}",
            cancelled[0]
        );
    }

    let listed = printed_by(&stage, &["attention", "list"]);
    assert!(
        listed.starts_with(&format!("{TASK}\titem {approval}\tapproval\t")),
        "{listed}"
    );
    printed_by(&stage, &["review", "approve", TASK]);
    stage.events_with(1, "task_closed");

    let shown = printed_by(&stage, &["task", "show", TASK]);
    assert!(shown.contains("\nstate\tdone\n"), "{shown}");
    assert_eq!(printed_by(&stage, &["attention", "list"]), "");
    assert_the_forged_check_touched_nothing(&stage, &worktree);
}
