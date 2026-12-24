use serde_json::{Map, Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HarnessTool {
    StepDone,
    Ask,
    Blocked,
}

impl HarnessTool {
    pub const ALL: [Self; 3] = [Self::StepDone, Self::Ask, Self::Blocked];

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tool| tool.name() == name)
    }

    pub fn refusal_of_unknown(name: &str) -> String {
        format!(
            "the harness offers no tool `{name}`: its tools are `step_done`, `ask` and `blocked`"
        )
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::StepDone => "step_done",
            Self::Ask => "ask",
            Self::Blocked => "blocked",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::StepDone => {
                "Signal that the current step of the task is done. The call returns at once: \
                 end the turn after it. The harness runs the checks of the step when the turn \
                 ends, and a failed check comes back with the next turn."
            }
            Self::Ask => {
                "Ask the human a question the step cannot go on without. The call returns at \
                 once: end the turn after it, the answer comes with the next turn."
            }
            Self::Blocked => {
                "Stop the step because it cannot go on: no access, a contradiction in the task, \
                 a broken environment. The call returns at once: end the turn after it, the \
                 human is told the reason."
            }
        }
    }

    pub fn answer_to_a_taken_call(self) -> &'static str {
        match self {
            Self::StepDone => {
                "The step is signalled ready. End the turn: the harness runs the checks of the \
                 step then, and a failed check comes back with the next turn."
            }
            Self::Ask => {
                "The question is passed to the human. End the turn: the answer comes with the \
                 next turn."
            }
            Self::Blocked => "The human is told that the step is blocked. End the turn.",
        }
    }

    pub fn input_schema(self) -> Map<String, Value> {
        match self {
            Self::StepDone => schema_of(
                json!({
                    "summary": {
                        "type": "string",
                        "description": "What was done on the step. A later session of the \
                                        task reads it instead of this conversation.",
                    },
                }),
                &["summary"],
            ),
            Self::Ask => schema_of(
                json!({
                    "question": { "type": "string" },
                    "options": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "The answers to choose from, when the question is a \
                                        choice.",
                    },
                    "recommended": {
                        "type": "string",
                        "description": "The option you would choose, word for word as in \
                                        `options`.",
                    },
                    "rationale": {
                        "type": "string",
                        "description": "Why the recommended option is the one to choose.",
                    },
                    "confidence": {
                        "type": "number",
                        "minimum": 0,
                        "maximum": 1,
                        "description": "How sure you are of the recommended option.",
                    },
                }),
                &["question"],
            ),
            Self::Blocked => schema_of(
                json!({
                    "reason": {
                        "type": "string",
                        "description": "Why the step cannot go on. The human reads it.",
                    },
                }),
                &["reason"],
            ),
        }
    }
}

fn schema_of(properties: Value, required: &[&str]) -> Map<String, Value> {
    Map::from_iter([
        ("type".to_owned(), json!("object")),
        ("properties".to_owned(), properties),
        ("required".to_owned(), json!(required)),
        ("additionalProperties".to_owned(), json!(false)),
    ])
}
