use std::path::PathBuf;
use std::time::Duration;

use agent_client_protocol::v1::schema::{
    PermissionOption, PermissionOptionKind, ToolCallStatus, ToolKind,
};
use serde_json::Map;
use toml::Value;

use super::ScenarioError;
use super::scenario_table::{ScenarioTable, text_of};

#[derive(Debug)]
pub(crate) enum Action {
    Message(String),
    ToolCall {
        id: String,
        title: String,
        kind: ToolKind,
        status: ToolCallStatus,
    },
    ToolCallUpdate {
        id: String,
        title: Option<String>,
        status: Option<ToolCallStatus>,
        output: Option<String>,
    },
    WriteFile {
        path: PathBuf,
        content: String,
    },
    Run(String),
    RequestPermission {
        id: String,
        title: String,
        kind: ToolKind,
        paths: Vec<PathBuf>,
        options: Vec<PermissionOption>,
    },
    Sleep(Duration),
    Hold,
    Hang,
    Exit(i32),
    Fail {
        code: i32,
        message: String,
        error_kind: Option<String>,
    },
    LateUpdate(String),
    TakeMode(String),
    HarnessTool {
        tool: String,
        arguments: Map<String, serde_json::Value>,
    },
}

impl Action {
    pub(crate) fn parse(table: &ScenarioTable<'_>) -> Result<Self, ScenarioError> {
        let Some((name, value)) = table.only_entry() else {
            return Err(ScenarioError::InvalidValue {
                field: table.path().to_owned(),
                expected: "a table that names exactly one action",
            });
        };
        let field = table.field(name);
        match name {
            "message" => Ok(Self::Message(text_of(field, value)?)),
            "tool_call" => tool_call(&ScenarioTable::of_value(field, value)?),
            "tool_call_update" => tool_call_update(&ScenarioTable::of_value(field, value)?),
            "write_file" => write_file(&ScenarioTable::of_value(field, value)?),
            "run" => Ok(Self::Run(text_of(field, value)?)),
            "request_permission" => request_permission(&ScenarioTable::of_value(field, value)?),
            "sleep" => milliseconds(field, value).map(Self::Sleep),
            "hold" => only_true(field, value).map(|()| Self::Hold),
            "hang" => only_true(field, value).map(|()| Self::Hang),
            "exit" => exit_code(field, value).map(Self::Exit),
            "fail" => fail(&ScenarioTable::of_value(field, value)?),
            "late_update" => Ok(Self::LateUpdate(text_of(field, value)?)),
            "take_mode" => Ok(Self::TakeMode(text_of(field, value)?)),
            "harness_tool" => harness_tool(&ScenarioTable::of_value(field, value)?),
            _ => Err(ScenarioError::UnknownField { field }),
        }
    }
}

fn tool_call(table: &ScenarioTable<'_>) -> Result<Action, ScenarioError> {
    table.refuse_keys_other_than(&["id", "title", "kind", "status"])?;
    Ok(Action::ToolCall {
        id: table.text("id")?,
        title: table.text("title")?,
        kind: tool_kind(table)?,
        status: tool_call_status(table)?.unwrap_or(ToolCallStatus::Completed),
    })
}

fn tool_call_update(table: &ScenarioTable<'_>) -> Result<Action, ScenarioError> {
    table.refuse_keys_other_than(&["id", "title", "status", "output"])?;
    Ok(Action::ToolCallUpdate {
        id: table.text("id")?,
        title: table.optional_text("title")?,
        status: tool_call_status(table)?,
        output: table.optional_text("output")?,
    })
}

fn tool_call_status(table: &ScenarioTable<'_>) -> Result<Option<ToolCallStatus>, ScenarioError> {
    match table.optional_text("status")?.as_deref() {
        None => Ok(None),
        Some("completed") => Ok(Some(ToolCallStatus::Completed)),
        Some("pending") => Ok(Some(ToolCallStatus::Pending)),
        Some("in_progress") => Ok(Some(ToolCallStatus::InProgress)),
        Some("failed") => Ok(Some(ToolCallStatus::Failed)),
        Some(_) => Err(ScenarioError::InvalidValue {
            field: table.field("status"),
            expected: "one of pending, in_progress, completed, failed",
        }),
    }
}

fn write_file(table: &ScenarioTable<'_>) -> Result<Action, ScenarioError> {
    table.refuse_keys_other_than(&["path", "content"])?;
    Ok(Action::WriteFile {
        path: PathBuf::from(table.text("path")?),
        content: table.text("content")?,
    })
}

fn request_permission(table: &ScenarioTable<'_>) -> Result<Action, ScenarioError> {
    table.refuse_keys_other_than(&["id", "title", "kind", "paths", "option"])?;
    let options = table
        .tables("option")?
        .iter()
        .map(permission_option)
        .collect::<Result<Vec<_>, _>>()?;
    if options.is_empty() {
        return Err(ScenarioError::MissingField {
            field: table.field("option"),
        });
    }
    Ok(Action::RequestPermission {
        id: table.text("id")?,
        title: table.text("title")?,
        kind: tool_kind(table)?,
        paths: table
            .texts("paths")?
            .into_iter()
            .map(PathBuf::from)
            .collect(),
        options,
    })
}

fn permission_option(table: &ScenarioTable<'_>) -> Result<PermissionOption, ScenarioError> {
    table.refuse_keys_other_than(&["id", "name", "kind"])?;
    let kind = match table.text("kind")?.as_str() {
        "allow_once" => PermissionOptionKind::AllowOnce,
        "allow_always" => PermissionOptionKind::AllowAlways,
        "reject_once" => PermissionOptionKind::RejectOnce,
        "reject_always" => PermissionOptionKind::RejectAlways,
        _ => {
            return Err(ScenarioError::InvalidValue {
                field: table.field("kind"),
                expected: "one of allow_once, allow_always, reject_once, reject_always",
            });
        }
    };
    Ok(PermissionOption::new(
        table.text("id")?,
        table.text("name")?,
        kind,
    ))
}

fn fail(table: &ScenarioTable<'_>) -> Result<Action, ScenarioError> {
    table.refuse_keys_other_than(&["code", "message", "error_kind"])?;
    Ok(Action::Fail {
        code: table.error_code("code")?,
        message: table.text("message")?,
        error_kind: table.optional_text("error_kind")?,
    })
}

fn harness_tool(table: &ScenarioTable<'_>) -> Result<Action, ScenarioError> {
    table.refuse_keys_other_than(&["tool", "arguments"])?;
    Ok(Action::HarnessTool {
        tool: table.text("tool")?,
        arguments: table.json_object("arguments")?,
    })
}

fn tool_kind(table: &ScenarioTable<'_>) -> Result<ToolKind, ScenarioError> {
    match table.optional_text("kind")?.as_deref() {
        None | Some("other") => Ok(ToolKind::Other),
        Some("read") => Ok(ToolKind::Read),
        Some("edit") => Ok(ToolKind::Edit),
        Some("delete") => Ok(ToolKind::Delete),
        Some("move") => Ok(ToolKind::Move),
        Some("search") => Ok(ToolKind::Search),
        Some("execute") => Ok(ToolKind::Execute),
        Some("think") => Ok(ToolKind::Think),
        Some("fetch") => Ok(ToolKind::Fetch),
        Some("switch_mode") => Ok(ToolKind::SwitchMode),
        Some(_) => Err(ScenarioError::InvalidValue {
            field: table.field("kind"),
            expected: "one of read, edit, delete, move, search, execute, think, fetch, \
                       switch_mode, other",
        }),
    }
}

fn only_true(field: String, value: &Value) -> Result<(), ScenarioError> {
    match value.as_bool() {
        Some(true) => Ok(()),
        _ => Err(ScenarioError::InvalidValue {
            field,
            expected: "true",
        }),
    }
}

fn milliseconds(field: String, value: &Value) -> Result<Duration, ScenarioError> {
    match value.as_integer().map(u64::try_from) {
        Some(Ok(milliseconds)) => Ok(Duration::from_millis(milliseconds)),
        _ => Err(ScenarioError::InvalidValue {
            field,
            expected: "a number of milliseconds",
        }),
    }
}

fn exit_code(field: String, value: &Value) -> Result<i32, ScenarioError> {
    match value.as_integer().map(u8::try_from) {
        Some(Ok(code)) => Ok(i32::from(code)),
        _ => Err(ScenarioError::InvalidValue {
            field,
            expected: "an exit code from 0 to 255",
        }),
    }
}
