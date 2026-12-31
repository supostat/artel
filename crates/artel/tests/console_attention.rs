#[path = "../../arteld/tests/daemon_stage/mod.rs"]
mod daemon_stage;
#[path = "../../arteld/tests/forged_lines/mod.rs"]
mod forged_lines;
#[path = "../../arteld/tests/killed_keeper/mod.rs"]
mod killed_keeper;
#[path = "../../arteld/tests/long_process/mod.rs"]
mod long_process;
mod operator_calls;
mod task_console;
#[path = "../../arteld/tests/task_stage/mod.rs"]
mod task_stage;

use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;

use artel_agents::start_time_of_process;
use artel_proto::{EventKind, Occurrence};
use daemon_stage::{Place, git, write_whole};
use forged_lines::{about_the_project, agent_started, forge};
use killed_keeper::{kill_the_keeper, only_note_on};
use long_process::LongProcess;
use operator_calls::{OperatorCall, pid_written_by, write_the_programs_of_the_caller};
use task_console::{
    TASK, accept_the_changed_files, answer_about_the_settings, artel, arteld,
    item_about_the_settings, item_in, number_of_the_last_attention, printed_by,
    question_about_the_unrecorded_settings,
};
use task_stage::{PROJECT, SCRIPTED_AGENT, TaskStage, events_named, process_is_alive, wait_until};

const JOURNAL: &str = "web/journal";
const FOREIGN_LINE: &str = "{\"type\":\"step_approved\"}";

const STEP_THE_HUMAN_APPROVES: &str = r#"
[[step]]
id = "implement"
instruction = "Implement the feature."
approve = true
"#;

const COMMAND_LEFT_IN_A_SESSION_OF_ITS_OWN: &str = "\
perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' sleep 600 > /dev/null 2>&1 &
echo $! > \"$(dirname \"$0\")/../left.pid\"";

const CHANGED_CONFIG: &str = "[gate]\nquick = []\n";

const QUESTION: &str = "Something other than arteld changed the journal of project `web`. \
                        Have you looked at what was found?";

fn stage_with_the_project() -> TaskStage {
    let stage = TaskStage::with_one_agent(arteld(), "operator-channel");
    write_the_programs_of_the_caller(&stage.stage, &stage.stage);
    stage.write_workflow("feature", STEP_THE_HUMAN_APPROVES);
    printed_by(
        &stage,
        &["project", "add", PROJECT, "web-repository", "--no-check"],
    );
    stage
}

fn let_the_agent_run(stage: &TaskStage, commands: &str) {
    stage.stage.write_program("commands-of-the-agent", commands);
    printed_by(
        stage,
        &["task", "create", PROJECT, "feature", "Add the cursor"],
    );
    stage.events_with_attention(1, "approval");
}

fn project_config(stage: &TaskStage) -> Option<String> {
    fs::read_to_string(
        stage
            .stage
            .data_directory()
            .join("projects/web/config.toml"),
    )
    .ok()
}

fn day_file_of(stage: &TaskStage) -> PathBuf {
    let journal = stage
        .stage
        .data_directory()
        .join("projects")
        .join(PROJECT)
        .join("journal");
    fs::read_dir(journal)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|file| file.extension().is_some_and(|found| found == "jsonl"))
        .max()
        .unwrap()
}

fn write_a_foreign_line(stage: &TaskStage) {
    writeln!(
        File::options()
            .append(true)
            .open(day_file_of(stage))
            .unwrap(),
        "{FOREIGN_LINE}"
    )
    .unwrap();
}

fn let_arteld_find_the_line(stage: &TaskStage) -> (u64, String) {
    stage.write_project_config(CHANGED_CONFIG);
    printed_by(stage, &["attention", "list"]);
    let events = stage.events();
    let [found] = events_named(&events, "foreign_lines_found")[..] else {
        panic!("the foreign line is found once");
    };
    let EventKind::ForeignLinesFound { file, .. } = &found.occurrence.kind else {
        panic!("not a finding");
    };
    (found.sequence_number, file.clone())
}

fn answer_about(subject: &str, number: u64, answer: [&str; 2]) -> Vec<String> {
    ["attention", "answer", subject, &number.to_string()]
        .into_iter()
        .chain(answer)
        .map(str::to_owned)
        .collect()
}

fn refusal_printed_for(stage: &TaskStage, arguments: &[String]) -> (Option<i32>, String) {
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let printed = artel(stage, &arguments);
    assert_eq!(printed.output, "");
    (printed.exit_code, printed.errors)
}

#[test]
fn question_about_the_journal_is_shown_beside_the_task_and_answered_by_its_address() {
    let stage = stage_with_the_project();
    let_the_agent_run(&stage, "");
    let approval = number_of_the_last_attention(&stage.events(), "approval");
    write_a_foreign_line(&stage);
    let (number, file) = let_arteld_find_the_line(&stage);
    accept_the_changed_files(&stage);
    let item = number.to_string();

    let listed = printed_by(&stage, &["attention", "list"]);
    let answered = printed_by(
        &stage,
        &["attention", "answer", JOURNAL, &item, "--option", "seen"],
    );
    let listed_after_the_answer = printed_by(&stage, &["attention", "list"]);
    let answered_about_the_task = printed_by(
        &stage,
        &[
            "attention",
            "answer",
            TASK,
            &approval.to_string(),
            "--option",
            "approve",
        ],
    );

    let item_of_the_task = format!(
        "web/1\titem {approval}\tapproval\tstep implement\tApprove step `implement`?\n\
         \trationale\tThe step has no gate: it got here by the ready signal.\n\
         \toption approve\tApprove the step\n\
         \toption reject\tReject it and return to step `implement`\n"
    );
    assert_eq!(
        listed,
        format!(
            "{JOURNAL}\titem {number}\tforeign_lines\t{QUESTION}\n\
             \toption seen\tI have looked at it\n\
             \toutput\tevent {number}, {file}: 1 foreign taken out\n\
             \toutput\t  {FOREIGN_LINE}\n\
             {item_of_the_task}"
        )
    );
    assert_eq!(answered, format!("{JOURNAL}\titem {number}\tanswered\n"));
    assert_eq!(listed_after_the_answer, item_of_the_task);
    assert!(answered_about_the_task.starts_with("web/1\t"));
    assert_eq!(
        events_named(&stage.events(), "foreign_lines_seen")[0]
            .occurrence
            .kind,
        EventKind::ForeignLinesSeen { found: number }
    );
}

#[test]
fn journal_arteld_cannot_verify_is_shown_beside_the_task_that_waits_and_accepted() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let mut stage = stage_with_the_project();
    let_the_agent_run(&stage, "");
    let approval = number_of_the_last_attention(&stage.events(), "approval");
    let written = stage.events().len();
    stage.stop_daemon();
    fs::remove_file(stage.stage.daemon_record().end_of_the_journal(PROJECT)).unwrap();
    stage.start_daemon_again();
    let number = events_named(&stage.events(), "unverified_journal_found")[0].sequence_number;
    let item = number.to_string();
    let wait_of_the_task = "waits\tno new work starts and the task does not close until you answer \
                            about the journal of the project, which arteld cannot verify: \
                            look at it with `artel attention list`\n";

    let listed = printed_by(&stage, &["attention", "list"]);
    let shown_before_the_answer = printed_by(&stage, &["task", "show", TASK]);
    let new_task = refusal_printed_for(
        &stage,
        &["task", "create", PROJECT, "feature", "Add the cursor"].map(str::to_owned),
    );
    let answered = printed_by(
        &stage,
        &["attention", "answer", JOURNAL, &item, "--option", "accept"],
    );
    let listed_after_the_answer = printed_by(&stage, &["attention", "list"]);
    let shown_after_the_answer = printed_by(&stage, &["task", "show", TASK]);

    let journal = fs::read_to_string(day_file_of(&stage)).unwrap();
    let lines: Vec<&str> = journal.lines().collect();
    assert!(lines[1].contains("\"type\":\"settings_changed\""));
    assert!(lines[written].contains("\"type\":\"daemon_stopped\""));
    let cause = "arteld has no record of where this journal ended";
    assert!(
        listed.starts_with(&format!(
            "{JOURNAL}\titem {number}\tunverified_journal\t\
             arteld cannot verify the journal of project `web` in the data directory {}: {cause}. \
             New work and the closing of tasks wait for your answer. \
             Do you accept the journal as it is now?\n\
             \toption accept\tAccept the journal\n\
             \toutput\tevent {number}: {cause}, lines taken without a check: {}\n\
             \toutput\tlines about approvals, closed tasks, stops of arteld and settings: 2\n\
             \toutput\t  {}\n\
             \toutput\t  {}\n\
             web/1\titem {approval}\t",
            stage.stage.data_directory().display(),
            written + 1,
            lines[1],
            lines[written],
        )),
        "{listed}"
    );
    assert!(
        shown_before_the_answer.contains(wait_of_the_task),
        "{shown_before_the_answer}"
    );
    assert_eq!(
        new_task,
        (
            Some(1),
            "artel: arteld refused: project `web` starts no new work until you answer about its \
             journal, which arteld cannot verify: look at it with `artel attention list`\n"
                .to_owned()
        )
    );
    assert_eq!(answered, format!("{JOURNAL}\titem {number}\tanswered\n"));
    assert!(listed_after_the_answer.starts_with(&format!("web/1\titem {approval}\t")));
    assert!(!shown_after_the_answer.contains("waits\t"));
}

#[test]
fn what_the_answer_ends_and_clears_away_is_shown_above_the_lines_of_the_unverified_journal() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let mut stage = stage_with_the_project();
    let_the_agent_run(&stage, "");
    let written = stage.events().len();
    stage.stop_daemon();
    let mut survivor = LongProcess::started_in_its_own_session();
    forge(
        &stage,
        [
            Occurrence {
                agent: Some(SCRIPTED_AGENT.to_owned()),
                ..agent_started(survivor.pid(), survivor.start_time())
            },
            about_the_project(EventKind::ReadinessStarted),
        ],
    );
    stage.start_daemon_again();
    let number = events_named(&stage.events(), "unverified_journal_found")[0].sequence_number;

    let listed = printed_by(&stage, &["attention", "list"]);

    let cause = "arteld has no record of where this journal ended";
    let shown_first = format!(
        "\toutput\tevent {number}: {cause}, lines taken without a check: {}\n\
         \toutput\tprocesses these lines name that still run: 1, \
         they end after you accept the journal\n\
         \toutput\t  process {} (sleep), started {}, named as agent `scripted` of task web/1\n\
         \toutput\tan interrupted readiness check is cleared away after you accept the journal, \
         by the accepted settings\n\
         \toutput\tlines about approvals, closed tasks, stops of arteld and settings: 2\n",
        written + 3,
        survivor.pid(),
        survivor.start_time(),
    );
    assert!(listed.contains(&shown_first), "{listed}");

    printed_by(
        &stage,
        &[
            "attention",
            "answer",
            JOURNAL,
            &number.to_string(),
            "--option",
            "accept",
        ],
    );
    survivor.wait_for_its_end();
}

#[test]
fn answer_that_the_queue_does_not_take_is_refused_with_the_reason() {
    let stage = stage_with_the_project();
    write_a_foreign_line(&stage);
    let (number, _) = let_arteld_find_the_line(&stage);

    let in_words = refusal_printed_for(
        &stage,
        &answer_about(JOURNAL, number, ["--text", "I have seen it"]),
    );
    let about_the_settings = refusal_printed_for(
        &stage,
        &answer_about("settings", number, ["--option", "accept"]),
    );
    let about_another_project = refusal_printed_for(
        &stage,
        &answer_about("api/journal", number, ["--option", "seen"]),
    );
    let (exit_code_of_a_wrong_address, about_a_wrong_address) = refusal_printed_for(
        &stage,
        &answer_about("journal", number, ["--option", "seen"]),
    );

    assert_eq!(
        in_words,
        (
            Some(1),
            format!(
                "artel: arteld refused: the journal of project `web`: \
                 item {number} takes one of its options, not an answer in words\n"
            )
        )
    );
    assert_eq!(
        about_the_settings,
        (
            Some(1),
            "artel: arteld refused: the settings: there is no open item in the attention queue\n"
                .to_owned()
        )
    );
    assert_eq!(
        about_another_project,
        (
            Some(1),
            "artel: arteld refused: project `api` is not registered\n".to_owned()
        )
    );
    assert_eq!(exit_code_of_a_wrong_address, Some(2));
    assert!(
        about_a_wrong_address.contains(
            "`journal` is not an address of the attention queue: \
             expected <project>/<number>, <project>/journal, settings or processes"
        ),
        "{about_a_wrong_address}"
    );
    assert!(events_named(&stage.events(), "foreign_lines_seen").is_empty());
}

#[test]
fn processes_left_by_an_agent_without_its_keeper_are_shown_and_ended_by_the_human() {
    let _place = Place::on_its_own();
    let stage = stage_with_the_project();
    let_the_agent_run(&stage, COMMAND_LEFT_IN_A_SESSION_OF_ITS_OWN);
    let approval = number_of_the_last_attention(&stage.events(), "approval");
    let left = pid_written_by(&stage.stage, "left");
    let started_at = start_time_of_process(left).unwrap();
    kill_the_keeper(&only_note_on(&stage));
    stage.events_with(1, "agent_keeper_lost");
    let wait_of_the_task = "waits\tno new work starts until you answer about the processes of an \
                            agent whose keeper was killed: look at them with \
                            `artel attention list`\n";

    let listed = printed_by(&stage, &["attention", "list"]);
    let item = item_in(&listed, "processes");
    let shown_before_the_answer = printed_by(&stage, &["task", "show", TASK]);
    let new_task = refusal_printed_for(
        &stage,
        &["task", "create", PROJECT, "feature", "Add the cursor"].map(str::to_owned),
    );
    let without_a_choice = refusal_printed_for(
        &stage,
        &answer_about("processes", item.parse().unwrap(), ["--option", "continue"]),
    );
    let answered = printed_by(
        &stage,
        &["attention", "answer", "processes", &item, "--option", "end"],
    );
    let listed_after_the_answer = printed_by(&stage, &["attention", "list"]);
    let shown_after_the_answer = printed_by(&stage, &["task", "show", TASK]);

    assert!(
        listed.starts_with(&format!(
            "processes\titem {item}\tagent_keeper_lost\t\
             The keeper of agent `scripted` of task web/1 was killed. \
             Project `web` waits for the answer. \
             The processes below may have been left by them. Do you want to end these processes?\n\
             \toption end\tEnd the processes and go on\n\
             \toption leave\tLeave the processes running and go on\n\
             \toutput\tprocess {left} (sleep), started {started_at}\n\
             web/1\titem {approval}\t"
        )),
        "{listed}"
    );
    assert!(
        shown_before_the_answer.contains(wait_of_the_task),
        "{shown_before_the_answer}"
    );
    assert_eq!(
        new_task,
        (
            Some(1),
            "artel: arteld refused: project `web` starts no new work until you answer about the \
             processes of an agent whose keeper was killed: look at them with \
             `artel attention list`\n"
                .to_owned()
        )
    );
    assert_eq!(
        without_a_choice,
        (
            Some(1),
            format!(
                "artel: arteld refused: the processes: \
                 item {item} has no option `continue`\n"
            )
        )
    );
    assert_eq!(answered, format!("processes\titem {item}\tanswered\n"));
    assert!(listed_after_the_answer.starts_with(&format!("web/1\titem {approval}\t")));
    assert!(!shown_after_the_answer.contains("waits\t"));
    wait_until("the end of the left process", || !process_is_alive(left));
}

#[test]
fn agent_cannot_say_for_the_human_that_the_foreign_lines_are_seen() {
    let stage = stage_with_the_project();
    write_a_foreign_line(&stage);
    let (number, _) = let_arteld_find_the_line(&stage);

    let_the_agent_run(
        &stage,
        &format!("call-artel by-the-agent attention answer {JOURNAL} {number} --option seen"),
    );

    assert_eq!(
        OperatorCall::named(&stage.stage, "by-the-agent"),
        OperatorCall::refused_because("agent `scripted` of task web/1 started this command")
    );
    assert!(events_named(&stage.events(), "foreign_lines_seen").is_empty());
    assert!(
        printed_by(&stage, &["attention", "list"])
            .starts_with(&format!("{JOURNAL}\titem {number}\t"))
    );
}

#[test]
fn changed_files_are_shown_with_their_difference_and_accepted_by_the_human() {
    let _place = Place::of_a_test_that_leaves_no_process();
    let stage = stage_with_the_project();
    let_the_agent_run(&stage, "");
    stage.write_project_config(CHANGED_CONFIG);

    let item = item_about_the_settings(&stage);
    let listed = printed_by(&stage, &["attention", "list"]);
    let answered = answer_about_the_settings(&stage, &item, "accept");
    let listed_after_the_answer = printed_by(&stage, &["attention", "list"]);

    assert!(
        listed.starts_with(&format!(
            "settings\titem {item}\tunaccepted_files\t\
             Files with settings changed while processes of artel worked: \
             agent `scripted` of task web/1. \
             The changes have no force until you answer. Project `web` waits for the answer. \
             Do you accept the changes?\n\
             \toption accept\tAccept the changes\n\
             \toption revert\tPut the accepted files back\n\
             \toutput\tadded projects/web/config.toml\n\
             \toutput\tprojects/web/config.toml\n\
             \toutput\t@@ -0,0 +1,2 @@\n\
             \toutput\t+[gate]\n\
             \toutput\t+quick = []\n\
             web/1\t"
        )),
        "{listed}"
    );
    assert_eq!(answered, format!("settings\titem {item}\tanswered\n"));
    assert!(listed_after_the_answer.starts_with("web/1\t"));
    assert_eq!(project_config(&stage).as_deref(), Some(CHANGED_CONFIG));
}

#[test]
fn settings_nobody_recorded_as_accepted_are_shown_whole_and_accepted_by_the_human() {
    let mut stage = stage_with_the_project();
    stage.stop_daemon();
    stage.stage.forget_the_daemon_record();
    stage.start_daemon_again();
    let number = events_named(&stage.events(), "unverified_journal_found")[0].sequence_number;
    printed_by(
        &stage,
        &[
            "attention",
            "answer",
            JOURNAL,
            &number.to_string(),
            "--option",
            "accept",
        ],
    );

    stage.stage.repository("docs-repository");
    let item = item_about_the_settings(&stage);
    let listed = printed_by(&stage, &["attention", "list"]);
    let new_project = refusal_printed_for(
        &stage,
        &["project", "add", "docs", "docs-repository", "--no-check"].map(str::to_owned),
    );
    let answered = answer_about_the_settings(&stage, &item, "accept");
    let listed_after_the_answer = printed_by(&stage, &["attention", "list"]);

    assert_eq!(
        listed,
        question_about_the_unrecorded_settings(
            &stage.stage,
            &stage.stage.data_directory(),
            &item,
            &[".gitignore", "workflows/feature.toml"],
        )
    );
    assert_eq!(
        new_project,
        (
            Some(1),
            "artel: arteld refused: the shared config waits for your answer: \
             look at it with `artel attention list`\n"
                .to_owned()
        )
    );
    assert_eq!(answered, format!("settings\titem {item}\tanswered\n"));
    assert_eq!(listed_after_the_answer, "");
}

#[test]
fn human_who_puts_the_accepted_files_back_is_told_where_the_rejected_ones_are() {
    let stage = stage_with_the_project();
    let_the_agent_run(&stage, "");
    stage.write_project_config(CHANGED_CONFIG);

    let item = item_about_the_settings(&stage);
    let answered = answer_about_the_settings(&stage, &item, "revert");
    let listed_after_the_answer = printed_by(&stage, &["attention", "list"]);

    let reference = format!("refs/artel/rejected/{item}");
    assert_eq!(
        answered,
        format!("settings\titem {item}\tanswered\tthe rejected files are kept in {reference}\n")
    );
    assert!(listed_after_the_answer.starts_with("web/1\t"));
    assert_eq!(project_config(&stage), None);
    assert_eq!(
        git(
            &stage.stage.data_directory(),
            &["show", &format!("{reference}:projects/web/config.toml")]
        ),
        CHANGED_CONFIG.trim_end()
    );
}

#[test]
fn agent_cannot_accept_for_the_human_the_files_it_changed() {
    let stage = stage_with_the_project();
    stage.stage.write_program(
        "commands-of-the-agent",
        "printf '[gate]\\nquick = []\\n' > ../../config.toml\n\
         wait-for item-about-the-settings || exit 1\n\
         item=$(cat \"$(dirname \"$0\")/../item-about-the-settings\")\n\
         call-artel by-the-agent attention answer settings \"$item\" --option accept",
    );
    printed_by(
        &stage,
        &["task", "create", PROJECT, "feature", "Add the cursor"],
    );
    wait_until("arteld to find what the agent changed", || {
        !events_named(&stage.events(), "unaccepted_files_found").is_empty()
    });

    let item = item_about_the_settings(&stage);
    write_whole(&stage.root().join("item-about-the-settings"), &item);
    let call = OperatorCall::named(&stage.stage, "by-the-agent");

    assert_eq!(
        call,
        OperatorCall::refused_because("agent `scripted` of task web/1 started this command")
    );
    assert!(events_named(&stage.events(), "unaccepted_files_decided").is_empty());
    assert_eq!(item_about_the_settings(&stage), item);
}
