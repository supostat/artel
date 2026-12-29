use super::line_difference::{DifferenceLine, Span};
use crate::visible_line::visible_line;

const LONGEST_LINE_IN_BYTES: usize = 1000;
const LONGEST_CHARACTER_IN_BYTES: usize = 4;

pub(super) struct ShownLine {
    pub(super) text: String,
    pub(super) is_cut: bool,
}

impl ShownLine {
    pub(super) fn of(line: &DifferenceLine) -> Self {
        match line {
            DifferenceLine::Place { accepted, found } => Self {
                text: format!("@@ -{} +{} @@", written(accepted), written(found)),
                is_cut: false,
            },
            DifferenceLine::Kept(content) => Self::with_a_sign(' ', content),
            DifferenceLine::Removed(content) => Self::with_a_sign('-', content),
            DifferenceLine::Added(content) => Self::with_a_sign('+', content),
        }
    }

    fn with_a_sign(sign: char, content: &[u8]) -> Self {
        let (line, end) = match content.strip_suffix(b"\n") {
            Some(line) => (line, ""),
            None => (content, " [no line feed at the end of the file]"),
        };
        let shown_length = shown_length_of(line);
        let left_out = line.len() - shown_length;
        let note = if left_out == 0 {
            String::new()
        } else {
            format!(" [{left_out} more bytes]")
        };
        Self {
            text: format!("{sign}{}{note}{end}", visible_line(&line[..shown_length])),
            is_cut: left_out > 0,
        }
    }
}

fn shown_length_of(line: &[u8]) -> usize {
    if line.len() <= LONGEST_LINE_IN_BYTES {
        return line.len();
    }
    let shortest = LONGEST_LINE_IN_BYTES - LONGEST_CHARACTER_IN_BYTES;
    (shortest..=LONGEST_LINE_IN_BYTES)
        .rev()
        .find(|end| !continues_a_character(line[*end]))
        .unwrap_or(LONGEST_LINE_IN_BYTES)
}

fn continues_a_character(byte: u8) -> bool {
    byte & 0b1100_0000 == 0b1000_0000
}

fn written(
    Span {
        lines_before,
        length,
    }: &Span,
) -> String {
    let first_line = if *length == 0 {
        *lines_before
    } else {
        lines_before + 1
    };
    format!("{first_line},{length}")
}
