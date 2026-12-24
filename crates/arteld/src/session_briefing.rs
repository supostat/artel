pub struct SessionBriefing {
    pub summaries_of_passed_steps: Vec<(String, Option<String>)>,
    pub changes_of_the_copy: String,
}

impl SessionBriefing {
    pub fn text(&self) -> Option<String> {
        if self.summaries_of_passed_steps.is_empty() && self.changes_of_the_copy.is_empty() {
            return None;
        }
        let mut text = "You continue a task that another session worked on.".to_owned();
        if !self.summaries_of_passed_steps.is_empty() {
            text.push_str("\n\nSteps passed so far:");
            for (step, summary) in &self.summaries_of_passed_steps {
                match summary {
                    Some(summary) => text.push_str(&format!("\n- `{step}`: {}", summary.trim())),
                    None => text.push_str(&format!("\n- `{step}`")),
                }
            }
        }
        if !self.changes_of_the_copy.is_empty() {
            text.push_str("\n\nChanges of the working copy since the task started:\n");
            text.push_str(&self.changes_of_the_copy);
        }
        Some(text)
    }
}
