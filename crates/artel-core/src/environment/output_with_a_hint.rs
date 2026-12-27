pub fn output_with_a_hint(output: &str, hint: Option<&str>) -> String {
    let Some(hint) = hint else {
        return output.to_owned();
    };
    let ends_in_the_middle_of_a_line = !output.is_empty() && !output.ends_with('\n');
    let end_of_the_line = if ends_in_the_middle_of_a_line {
        "\n"
    } else {
        ""
    };
    format!("{output}{end_of_the_line}{hint}")
}
