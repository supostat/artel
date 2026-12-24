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
    Ok(format!(
        "{}/{}\t{}\t{branch}\t{changes}\t{task}",
        copy.project, copy.task, copy.directory
    ))
}
