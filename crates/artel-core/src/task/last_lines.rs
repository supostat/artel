pub fn last_lines(text: &str, line_count: u32) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let kept_line_count = usize::try_from(line_count).unwrap_or(usize::MAX);
    lines[lines.len().saturating_sub(kept_line_count)..].join("\n")
}
