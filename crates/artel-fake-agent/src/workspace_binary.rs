use std::collections::HashMap;
use std::env;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};

use escargot::CargoBuild;

use super::WorkspaceBinaryError;

static BUILT: OnceLock<Mutex<HashMap<(String, String), PathBuf>>> = OnceLock::new();

pub fn variable_with_the_path_of(binary: &str) -> String {
    format!("BUILT_{}", binary.replace('-', "_").to_uppercase())
}

pub fn workspace_binary(package: &str, binary: &str) -> Result<PathBuf, WorkspaceBinaryError> {
    if let Some(built_before_the_tests) = env::var_os(variable_with_the_path_of(binary)) {
        return Ok(PathBuf::from(built_before_the_tests));
    }
    let mut built = BUILT
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let name = (package.to_owned(), binary.to_owned());
    if let Some(path) = built.get(&name) {
        return Ok(path.clone());
    }
    let build = CargoBuild::new()
        .package(package)
        .bin(binary)
        .current_release()
        .run()
        .map_err(|failure| WorkspaceBinaryError {
            package: package.to_owned(),
            binary: binary.to_owned(),
            reason: failure.to_string(),
        })?;
    let path = build.path().to_owned();
    built.insert(name, path.clone());
    Ok(path)
}
