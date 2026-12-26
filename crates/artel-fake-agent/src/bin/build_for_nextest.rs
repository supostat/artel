use std::env;
use std::error::Error;
use std::fs::File;
use std::io::Write;

use artel_fake_agent::{variable_with_the_path_of, workspace_binary};

const PACKAGES_AND_BINARIES_THE_TESTS_RUN: [(&str, &str); 2] = [
    ("artel-fake-agent", "artel-fake-agent"),
    ("arteld", "arteld"),
];

fn main() -> Result<(), Box<dyn Error>> {
    let file_with_the_variables = env::var_os("NEXTEST_ENV")
        .ok_or("only cargo nextest runs this program: NEXTEST_ENV is not set")?;
    let mut variables_of_the_tests = File::options().append(true).open(file_with_the_variables)?;
    for (package, binary) in PACKAGES_AND_BINARIES_THE_TESTS_RUN {
        let path = workspace_binary(package, binary)?;
        writeln!(
            variables_of_the_tests,
            "{}={}",
            variable_with_the_path_of(binary),
            path.display()
        )?;
    }
    Ok(())
}
