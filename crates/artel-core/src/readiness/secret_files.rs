const NAMES: [&str; 2] = [".netrc", ".npmrc"];
const BEGINNINGS: [&str; 3] = [".env", "credentials", "secrets"];
const ENDINGS: [&str; 4] = [".key", ".p12", ".pem", ".pfx"];

pub fn secrets_among<'path>(paths: impl IntoIterator<Item = &'path str>) -> Vec<String> {
    paths
        .into_iter()
        .filter(|path| path.split('/').any(names_a_secret))
        .map(str::to_owned)
        .collect()
}

fn names_a_secret(name: &str) -> bool {
    let name = name.to_lowercase();
    NAMES.contains(&name.as_str())
        || BEGINNINGS
            .iter()
            .any(|beginning| name.starts_with(beginning))
        || ENDINGS.iter().any(|ending| name.ends_with(ending))
}
