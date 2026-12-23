use super::{DecisionOption, DecisionPoint};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentQuestion {
    pub question: String,
    pub options: Vec<String>,
    pub recommended: Option<String>,
    pub rationale: Option<String>,
}

impl AgentQuestion {
    pub fn decision_point(&self) -> DecisionPoint {
        let options = self.decision_options();
        let recommended = self.recommended.as_ref().and_then(|recommended| {
            options
                .iter()
                .find(|option| &option.label == recommended)
                .map(|option| option.id.clone())
        });
        DecisionPoint {
            question: self.question.clone(),
            options,
            recommended,
            rationale: self.rationale.clone(),
        }
    }

    pub(crate) fn option_text(&self, option_id: &str) -> Option<String> {
        self.decision_options()
            .into_iter()
            .find(|option| option.id == option_id)
            .map(|option| option.label)
    }

    fn decision_options(&self) -> Vec<DecisionOption> {
        self.options
            .iter()
            .zip(1..)
            .map(|(option, ordinal)| {
                let ordinal: usize = ordinal;
                DecisionOption::new(&ordinal.to_string(), option.clone())
            })
            .collect()
    }
}
