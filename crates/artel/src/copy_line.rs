use artel_proto::ListedCopy;

use crate::wire_name::wire_name;

pub fn copy_line(copy: &ListedCopy) -> Result<String, serde_json::Error> {
    let branch = copy.branch.as_ref().map_or_else(
        || "no branch".to_owned(),
        |branch| format!("branch {branch}"),
    );
    let changes = if copy.uncommitted_changes {
        "uncommitted changes"
    } else {
        "clean"
    };
    let task = match copy.outcome {
        Some(outcome) => format!("task {}", wire_name(&outcome)?),
        None => "task open".to_owned(),
    };
    let mut line = format!(
        "{}/{}\t{}\t{branch}\t{changes}\t{task}",
        copy.project, copy.task, copy.directory
    );
    if let Some(removal_date) = copy.removal_date {
        line.push_str(&format!("\tremoval {removal_date}"));
    }
    if let Some(reason) = &copy.kept_because {
        let reason_in_one_line = reason.lines().collect::<Vec<_>>().join(" ");
        line.push_str(&format!("\tkept: {reason_in_one_line}"));
    }
    Ok(line)
}
