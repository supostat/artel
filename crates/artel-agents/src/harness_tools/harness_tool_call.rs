use artel_core::attention::AgentQuestion;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::{HarnessTool, ToolRequest};

#[derive(Debug, Clone, PartialEq)]
pub enum HarnessToolCall {
    StepDone {
        summary: String,
    },
    Ask {
        question: AgentQuestion,
        confidence: Option<f64>,
    },
    Blocked {
        reason: String,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StepDoneArguments {
    summary: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AskArguments {
    question: String,
    #[serde(default)]
    options: Vec<String>,
    recommended: Option<String>,
    rationale: Option<String>,
    confidence: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BlockedArguments {
    reason: String,
}

impl HarnessToolCall {
    pub fn tool(&self) -> HarnessTool {
        match self {
            Self::StepDone { .. } => HarnessTool::StepDone,
            Self::Ask { .. } => HarnessTool::Ask,
            Self::Blocked { .. } => HarnessTool::Blocked,
        }
    }

    pub fn read(request: &ToolRequest) -> Result<Self, String> {
        let Some(tool) = HarnessTool::named(&request.tool) else {
            return Err(HarnessTool::refusal_of_unknown(&request.tool));
        };
        match tool {
            HarnessTool::StepDone => {
                let StepDoneArguments { summary } = arguments_of(tool, request)?;
                refuse_blank(tool, "summary", &summary)?;
                Ok(Self::StepDone { summary })
            }
            HarnessTool::Ask => {
                let AskArguments {
                    question,
                    options,
                    recommended,
                    rationale,
                    confidence,
                } = arguments_of(tool, request)?;
                refuse_blank(tool, "question", &question)?;
                for option in &options {
                    refuse_blank(tool, "options", option)?;
                }
                if let Some(recommended) = &recommended
                    && !options.contains(recommended)
                {
                    return Err(format!(
                        "`ask`: `recommended` has to repeat one of `options` word for word, \
                         `{recommended}` is not among them"
                    ));
                }
                if let Some(confidence) = confidence
                    && !(0.0..=1.0).contains(&confidence)
                {
                    return Err(format!(
                        "`ask`: `confidence` is a number from 0 to 1, not {confidence}"
                    ));
                }
                Ok(Self::Ask {
                    question: AgentQuestion {
                        question,
                        options,
                        recommended,
                        rationale,
                    },
                    confidence,
                })
            }
            HarnessTool::Blocked => {
                let BlockedArguments { reason } = arguments_of(tool, request)?;
                refuse_blank(tool, "reason", &reason)?;
                Ok(Self::Blocked { reason })
            }
        }
    }
}

fn arguments_of<Arguments: DeserializeOwned>(
    tool: HarnessTool,
    request: &ToolRequest,
) -> Result<Arguments, String> {
    serde_json::from_value(Value::Object(request.arguments.clone()))
        .map_err(|mismatch| format!("`{}`: {mismatch}", tool.name()))
}

fn refuse_blank(tool: HarnessTool, argument: &str, text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err(format!("`{}`: `{argument}` is empty", tool.name()));
    }
    Ok(())
}
