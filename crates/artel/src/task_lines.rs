use artel_proto::{
    BranchCommit, CheckedBranch, ListedTask, RemovedCopy, Restoration, SavedWork, ShownBranch,
    ShownRefusal, ShownStep, ShownTask, TaskOutcome, UncommittedWork, WrittenRemark,
};

use crate::wire_name::wire_name;

const MADE_BEFORE_THE_TASK: &str = "made before the task";

pub fn listed_task_line(task: &ListedTask) -> Result<String, serde_json::Error> {
    let mut line = format!(
        "{}/{}\t{}\t{}",
        task.project,
        task.task,
        whereabouts(
            task.outcome,
            task.step.as_deref(),
            task.paused,
            task.skipped_after_the_pause
        )?,
        task.title
    );
    if let Some(continued_task) = task.continues {
        line.push_str(&format!("\tcontinues {}/{continued_task}", task.project));
    }
    Ok(line)
}

pub fn shown_task_lines(task: &ShownTask) -> Result<Vec<String>, serde_json::Error> {
    let current_step = task
        .steps
        .iter()
        .find(|step| step.progress == artel_proto::StepProgress::Current)
        .map(|step| step.id.as_str());
    let mut lines = vec![
        format!("{}/{}\t{}", task.project, task.task, task.title),
        format!("workflow\t{}", task.workflow),
        format!(
            "state\t{}",
            whereabouts(
                task.outcome,
                current_step,
                task.paused,
                task.skipped_after_the_pause
            )?
        ),
    ];
    if let Some(continued_task) = task.continues {
        lines.push(format!("continues\t{}/{continued_task}", task.project));
    }
    lines.extend(task.saved_work.as_ref().and_then(uncommitted_changes_line));
    if let Some(next_task) = task.continued_by {
        lines.push(format!("continued by\t{}/{next_task}", task.project));
    }
    lines.push(format!("turns\t{}", task.last_turn));
    if let Some(copy) = &task.copy {
        lines.push(format!(
            "copy\t{}\tbranch {}\tbase {}",
            copy.directory, copy.branch, copy.base
        ));
    }
    lines.extend(task.removed_copy.as_ref().map(removed_copy_line));
    if let Some(branch) = &task.branch {
        lines.extend(branch_lines(branch));
    }
    if let Some(reason) = &task.stalled {
        lines.push(format!("stands still\t{reason}"));
    }
    for step in &task.steps {
        lines.push(step_line(step)?);
    }
    lines.extend(task.refusals.iter().map(refusal_line));
    lines.extend(task.remarks.iter().flat_map(remark_lines));
    Ok(lines)
}

fn uncommitted_changes_line(saved_work: &SavedWork) -> Option<String> {
    let what_became_of_them = match saved_work.uncommitted {
        UncommittedWork::Absent => return None,
        UncommittedWork::CarriedOver => "carried over from",
        UncommittedWork::LeftInTheCheckpoint => "left in",
    };
    Some(format!(
        "uncommitted changes\t{what_became_of_them} {}",
        saved_work.checkpoint
    ))
}

fn removed_copy_line(removed_copy: &RemovedCopy) -> String {
    let mut line = format!("copy removed\t{}", removed_copy.removed_at);
    match removed_copy.after_days {
        Some(1) => line.push_str("\tafter 1 day"),
        Some(days) => line.push_str(&format!("\tafter {days} days")),
        None => {}
    }
    if let Some(checkpoint) = &removed_copy.checkpoint {
        line.push_str(&format!("\tuncommitted changes in {checkpoint}"));
    }
    line
}

fn refusal_line(refusal: &ShownRefusal) -> String {
    let who = refusal.agent.as_ref().map_or_else(
        || "a command of the project".to_owned(),
        |agent| format!("agent {agent}"),
    );
    format!(
        "refused\t{}\t{who}\t{}, last at {}",
        refusal.operation, refusal.times, refusal.last_at
    )
}

fn remark_lines(remark: &WrittenRemark) -> Vec<String> {
    let place = match (&remark.file, remark.line) {
        (Some(file), Some(line)) => format!("{file}:{line}"),
        (Some(file), None) => file.clone(),
        (None, _) => "no file".to_owned(),
    };
    let mut lines_of_the_text = remark.text.lines();
    let first_line = lines_of_the_text.next().unwrap_or_default();
    [format!("remark\t{place}\t{first_line}")]
        .into_iter()
        .chain(lines_of_the_text.map(|line| format!("\ttext\t{line}")))
        .collect()
}

fn branch_lines(branch: &ShownBranch) -> Vec<String> {
    let Some(last_check) = &branch.last_check else {
        return vec![format!("branch\t{}\tnot checked", branch.name)];
    };
    let mut branch_line = format!(
        "branch\t{}\tcommits {}",
        branch.name,
        last_check.commits.len()
    );
    let earlier_commits = last_check
        .commits
        .iter()
        .filter(|commit| commit.earlier)
        .count();
    if earlier_commits > 0 {
        branch_line.push_str(&format!("\t{earlier_commits} {MADE_BEFORE_THE_TASK}"));
    }
    if let Some(lag) = &last_check.lag {
        branch_line.push_str(&format!(
            "\tbehind the main branch by {}",
            lag.commits_behind
        ));
    }
    if branch.sync_refused {
        branch_line.push_str("\tsync refused");
    }
    if let Some(place_of_the_copy) = place_of_a_misplaced_copy(&branch.name, last_check) {
        branch_line.push_str(&format!("\t{place_of_the_copy}"));
    }
    if let Some(operation) = &last_check.unfinished_operation {
        branch_line.push_str(&format!("\tgit {operation} not finished"));
    }
    let commits = last_check.commits.iter().map(commit_line);
    let uncommitted = last_check
        .uncommitted
        .iter()
        .map(|file| format!("uncommitted\t{file}"));
    [branch_line]
        .into_iter()
        .chain(commits)
        .chain(uncommitted)
        .collect()
}

fn commit_line(commit: &BranchCommit) -> String {
    let mut line = format!(
        "commit\t{}\t{}\t{}",
        commit.commit, commit.author, commit.subject
    );
    if commit.earlier {
        line.push_str(&format!("\t{MADE_BEFORE_THE_TASK}"));
    }
    line
}

fn place_of_a_misplaced_copy(
    branch_of_the_task: &str,
    last_check: &CheckedBranch,
) -> Option<String> {
    match &last_check.current_branch {
        Some(current_branch) if current_branch == branch_of_the_task => None,
        Some(current_branch) => Some(format!("copy on branch {current_branch}")),
        None => Some("copy on no branch".to_owned()),
    }
}

pub fn restoration_line(restoration: &Restoration) -> String {
    format!(
        "restored {}\tthe files as they were before the restore are kept at {}",
        restoration.restored, restoration.saved_before_the_restore
    )
}

fn whereabouts(
    outcome: Option<TaskOutcome>,
    current_step: Option<&str>,
    paused: bool,
    skipped_after_the_pause: bool,
) -> Result<String, serde_json::Error> {
    let mut whereabouts = match (outcome, current_step) {
        (Some(outcome), _) => wire_name(&outcome)?,
        (None, Some(step)) => format!("on step {step}"),
        (None, None) => "not on a step yet".to_owned(),
    };
    if paused {
        whereabouts.push_str(", paused");
    }
    if skipped_after_the_pause {
        whereabouts.push_str(", skipped after resume");
    }
    Ok(whereabouts)
}

fn step_line(step: &ShownStep) -> Result<String, serde_json::Error> {
    let gate = match &step.gate {
        None => "no gate".to_owned(),
        Some(gate) => {
            let attempt = gate
                .attempt
                .map_or_else(String::new, |attempt| format!(" on attempt {attempt}"));
            format!(
                "gate {}{attempt}: {}",
                wire_name(&gate.state)?,
                gate.commands.join("; ")
            )
        }
    };
    let condition = match &step.condition {
        None => String::new(),
        Some(condition) => format!(
            "\tcondition {}: {}",
            wire_name(&condition.state)?,
            condition.commands.join("; ")
        ),
    };
    Ok(format!(
        "step\t{}\t{}\t{}\trole {}\t{gate}{condition}",
        step.id,
        wire_name(&step.progress)?,
        wire_name(&step.mode)?,
        step.role
    ))
}
