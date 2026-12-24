pub fn printed_test_count(standard_output: &str) -> Option<u64> {
    standard_output.trim().parse().ok()
}
