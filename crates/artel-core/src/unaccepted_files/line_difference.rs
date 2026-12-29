const LINES_AROUND_A_CHANGE: usize = 3;
const LARGEST_TABLE: usize = 4_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DifferenceLine<'content> {
    Place { accepted: Span, found: Span },
    Kept(&'content [u8]),
    Removed(&'content [u8]),
    Added(&'content [u8]),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Span {
    pub(super) lines_before: usize,
    pub(super) length: usize,
}

impl DifferenceLine<'_> {
    fn is_a_change(&self) -> bool {
        matches!(self, Self::Removed(_) | Self::Added(_))
    }
}

pub(super) fn difference_between<'content>(
    accepted: &'content [u8],
    found: &'content [u8],
) -> Vec<DifferenceLine<'content>> {
    let accepted = lines_of(accepted);
    let found = lines_of(found);
    let kept_before = common_length(accepted.iter(), found.iter());
    let kept_after = common_length(
        accepted[kept_before..].iter().rev(),
        found[kept_before..].iter().rev(),
    );
    let end_of_the_accepted = accepted.len() - kept_after;
    let end_of_the_found = found.len() - kept_after;
    let lines_before = kept_before.saturating_sub(LINES_AROUND_A_CHANGE);
    let mut lines = kept(&accepted[lines_before..kept_before]);
    lines.extend(changes_between(
        &accepted[kept_before..end_of_the_accepted],
        &found[kept_before..end_of_the_found],
    ));
    let end_of_the_context = accepted
        .len()
        .min(end_of_the_accepted + LINES_AROUND_A_CHANGE);
    lines.extend(kept(&accepted[end_of_the_accepted..end_of_the_context]));
    with_places(&lines, lines_before)
}

fn lines_of(content: &[u8]) -> Vec<&[u8]> {
    content.split_inclusive(|byte| *byte == b'\n').collect()
}

fn common_length<'content>(
    accepted: impl Iterator<Item = &'content &'content [u8]>,
    found: impl Iterator<Item = &'content &'content [u8]>,
) -> usize {
    accepted
        .zip(found)
        .take_while(|(accepted, found)| accepted == found)
        .count()
}

fn kept<'content>(lines: &[&'content [u8]]) -> Vec<DifferenceLine<'content>> {
    lines
        .iter()
        .map(|line| DifferenceLine::Kept(line))
        .collect()
}

fn changes_between<'content>(
    accepted: &[&'content [u8]],
    found: &[&'content [u8]],
) -> Vec<DifferenceLine<'content>> {
    let removed = accepted.iter().map(|line| DifferenceLine::Removed(line));
    let added = found.iter().map(|line| DifferenceLine::Added(line));
    let width = found.len() + 1;
    let size_of_the_table = (accepted.len() + 1).saturating_mul(width);
    if size_of_the_table > LARGEST_TABLE {
        return removed.chain(added).collect();
    }
    let mut longest_common = vec![0_u32; size_of_the_table];
    for (row, accepted_line) in accepted.iter().enumerate().rev() {
        for (column, found_line) in found.iter().enumerate().rev() {
            let below = (row + 1) * width + column;
            longest_common[row * width + column] = if accepted_line == found_line {
                longest_common[below + 1] + 1
            } else {
                longest_common[below].max(longest_common[row * width + column + 1])
            };
        }
    }
    let mut lines = Vec::new();
    let (mut row, mut column) = (0, 0);
    while row < accepted.len() && column < found.len() {
        if accepted[row] == found[column] {
            lines.push(DifferenceLine::Kept(accepted[row]));
            row += 1;
            column += 1;
        } else if longest_common[(row + 1) * width + column]
            >= longest_common[row * width + column + 1]
        {
            lines.push(DifferenceLine::Removed(accepted[row]));
            row += 1;
        } else {
            lines.push(DifferenceLine::Added(found[column]));
            column += 1;
        }
    }
    lines.extend(removed.skip(row));
    lines.extend(added.skip(column));
    lines
}

fn with_places<'content>(
    lines: &[DifferenceLine<'content>],
    lines_before: usize,
) -> Vec<DifferenceLine<'content>> {
    let marked: Vec<(bool, DifferenceLine<'content>)> = lines
        .iter()
        .enumerate()
        .map(|(position, line)| {
            let nearest = position.saturating_sub(LINES_AROUND_A_CHANGE);
            let farthest = lines.len().min(position + LINES_AROUND_A_CHANGE + 1);
            let is_near_a_change = lines[nearest..farthest]
                .iter()
                .any(DifferenceLine::is_a_change);
            (is_near_a_change, *line)
        })
        .collect();
    let mut shown = Vec::new();
    let mut lines_before = (lines_before, lines_before);
    for block in marked.chunk_by(|(left, _), (right, _)| left == right) {
        let length_without = |left_out: fn(&DifferenceLine<'content>) -> bool| {
            block.iter().filter(|(_, line)| !left_out(line)).count()
        };
        let accepted = Span {
            lines_before: lines_before.0,
            length: length_without(|line| matches!(line, DifferenceLine::Added(_))),
        };
        let found = Span {
            lines_before: lines_before.1,
            length: length_without(|line| matches!(line, DifferenceLine::Removed(_))),
        };
        lines_before = (
            accepted.lines_before + accepted.length,
            found.lines_before + found.length,
        );
        if block.iter().any(|(is_near_a_change, _)| *is_near_a_change) {
            shown.push(DifferenceLine::Place { accepted, found });
            shown.extend(block.iter().map(|(_, line)| *line));
        }
    }
    shown
}
