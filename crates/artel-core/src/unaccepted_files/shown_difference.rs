#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ShownDifference {
    pub lines: Vec<String>,
    pub lines_left_out: usize,
    pub has_a_cut_line: bool,
    pub leaves_out_a_large_file: bool,
}

impl ShownDifference {
    pub fn is_whole(&self) -> bool {
        self.lines_left_out == 0 && !self.has_a_cut_line && !self.leaves_out_a_large_file
    }
}
