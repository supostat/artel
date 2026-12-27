use serde_json::{Map, Value};

use super::CommittedFiles;
use super::committed_files::PACKAGE_FILE;
use super::package_manager::PackageManager;

const STUB_WRITTEN_BY_NPM_INIT: &str = "no test specified";
const VITEST: &str = "vitest";

pub(super) struct NodeProject {
    package_manager: PackageManager,
    scripts: Map<String, Value>,
    has_vitest: bool,
}

impl NodeProject {
    pub(super) fn read(files: &CommittedFiles) -> Result<Option<Self>, serde_json::Error> {
        let Some(package_file) = files.text_of(PACKAGE_FILE) else {
            return Ok(None);
        };
        let package: Value = serde_json::from_str(package_file)?;
        let scripts = package
            .get("scripts")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        Ok(Some(Self {
            package_manager: PackageManager::of(files),
            scripts,
            has_vitest: ["dependencies", "devDependencies"]
                .iter()
                .any(|dependencies| package[dependencies].get(VITEST).is_some()),
        }))
    }

    pub(super) fn installation(&self) -> &'static str {
        self.package_manager.installation()
    }

    pub(super) fn test_count(&self) -> Option<String> {
        self.has_vitest.then(|| {
            let list = self
                .package_manager
                .run_of_an_installed_program("vitest list");
            format!("{list} | grep -c ' > '")
        })
    }

    pub(super) fn run_of(&self, script: &str) -> Option<String> {
        let text = self.scripts.get(script)?.as_str()?;
        (!text.contains(STUB_WRITTEN_BY_NPM_INIT)).then(|| self.package_manager.run_of(script))
    }
}
