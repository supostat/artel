use std::path::Path;

use agent_client_protocol::v1::schema::ToolCallUpdateFields;

use super::permission_boundary::paths_named_by;

pub(crate) fn description_of(call: &str, tool_call: &ToolCallUpdateFields) -> String {
    let title = match &tool_call.title {
        Some(title) => title.clone(),
        None => format!("tool call {call}"),
    };
    let mut paths_missing_in_the_title: Vec<String> = Vec::new();
    for path in paths_named_by(tool_call) {
        let path_as_text = path.display().to_string();
        if !ends_with_the_path(&title, path) && !paths_missing_in_the_title.contains(&path_as_text)
        {
            paths_missing_in_the_title.push(path_as_text);
        }
    }
    if paths_missing_in_the_title.is_empty() {
        title
    } else {
        format!("{title}: {}", paths_missing_in_the_title.join(", "))
    }
}

fn ends_with_the_path(title: &str, path: &Path) -> bool {
    title
        .strip_suffix(&path.display().to_string())
        .is_some_and(|before_the_path| before_the_path.ends_with(' '))
}
