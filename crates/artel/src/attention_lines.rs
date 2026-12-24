use artel_proto::ListedAttention;

use crate::wire_name::wire_name;

pub fn attention_lines(attention: &ListedAttention) -> Result<Vec<String>, serde_json::Error> {
    let step = attention
        .step
        .as_ref()
        .map_or_else(String::new, |step| format!("\tstep {step}"));
    let mut lines = vec![format!(
        "{}/{}\titem {}\t{}{step}\t{}",
        attention.project,
        attention.task,
        attention.number,
        wire_name(&attention.reason)?,
        attention.question
    )];
    if let Some(rationale) = &attention.rationale {
        lines.push(format!("\trationale\t{rationale}"));
    }
    for option in &attention.options {
        let recommendation = if attention.recommended.as_ref() == Some(&option.id) {
            "\trecommended"
        } else {
            ""
        };
        lines.push(format!(
            "\toption {}\t{}{recommendation}",
            option.id, option.label
        ));
    }
    if let Some(output) = &attention.output {
        lines.extend(output.lines().map(|line| format!("\toutput\t{line}")));
    }
    Ok(lines)
}
