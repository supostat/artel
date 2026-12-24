use artel_proto::{ListedTask, Restoration, ShownStep, ShownTask, TaskOutcome};

use crate::wire_name::wire_name;

pub fn listed_task_line(task: &ListedTask) -> Result<String, serde_json::Error> {
    Ok(format!(
        "{}/{}\t{}\t{}",
        task.project,
        task.task,
        whereabouts(task.outcome, task.step.as_deref())?,
        task.title
    ))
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
        format!("state\t{}", whereabouts(task.outcome, current_step)?),
        format!("turns\t{}", task.last_turn),
    ];
    if let Some(copy) = &task.copy {
        lines.push(format!(
            "copy\t{}\tbranch {}\tbase {}",
            copy.directory, copy.branch, copy.base
        ));
    }
    if let Some(reason) = &task.stalled {
        lines.push(format!("stands still\t{reason}"));
    }
    for step in &task.steps {
        lines.push(step_line(step)?);
    }
    Ok(lines)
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
) -> Result<String, serde_json::Error> {
    Ok(match (outcome, current_step) {
        (Some(outcome), _) => wire_name(&outcome)?,
        (None, Some(step)) => format!("on step {step}"),
        (None, None) => "not on a step yet".to_owned(),
    })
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
    Ok(format!(
        "step\t{}\t{}\t{}\trole {}\t{gate}",
        step.id,
        wire_name(&step.progress)?,
        wire_name(&step.mode)?,
        step.role
    ))
}
