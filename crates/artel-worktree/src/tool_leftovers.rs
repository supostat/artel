const DIRECTORIES_OF_DEPENDENCIES: [&str; 11] = [
    ".bundle",
    ".pnpm-store",
    ".venv",
    ".yarn",
    "Pods",
    "__pycache__",
    "bower_components",
    "bundle",
    "node_modules",
    "vendor",
    "venv",
];

const DIRECTORIES_OF_BUILDS: [&str; 27] = [
    ".angular",
    ".cache",
    ".gradle",
    ".mypy_cache",
    ".next",
    ".nuxt",
    ".nyc_output",
    ".output",
    ".parcel-cache",
    ".pytest_cache",
    ".ruff_cache",
    ".sass-cache",
    ".svelte-kit",
    ".terraform",
    ".tox",
    ".turbo",
    ".vite",
    "DerivedData",
    "build",
    "coverage",
    "dist",
    "log",
    "logs",
    "out",
    "target",
    "temp",
    "tmp",
];

const DIRECTORIES_OF_EDITORS: [&str; 6] = [".fleet", ".history", ".idea", ".vs", ".vscode", ".zed"];

const FILES_OF_TOOLS: [&str; 4] = [".DS_Store", ".eslintcache", "Thumbs.db", "desktop.ini"];

const ENDINGS_OF_EDITOR_FILES: [&str; 3] = [".swo", ".swp", "~"];

pub(crate) fn is_a_directory_of_a_tool(name: &str) -> bool {
    DIRECTORIES_OF_DEPENDENCIES.contains(&name)
        || DIRECTORIES_OF_BUILDS.contains(&name)
        || DIRECTORIES_OF_EDITORS.contains(&name)
}

pub(crate) fn is_a_file_of_a_tool(name: &str) -> bool {
    FILES_OF_TOOLS.contains(&name)
        || ENDINGS_OF_EDITOR_FILES
            .iter()
            .any(|ending| name.ends_with(ending))
}
