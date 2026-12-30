use std::str;

use jiff::Timestamp;

use crate::fingerprint::Fingerprint;

const NO_SHARED_CONFIG: &str = "none";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcceptedSettings {
    pub accepted_at: Timestamp,
    pub revision: String,
    pub files_sha256: String,
    pub shared_config_sha256: Option<String>,
}

impl AcceptedSettings {
    pub(super) fn written_in(content: &[u8]) -> Option<Self> {
        let lines: Vec<&str> = str::from_utf8(content)
            .ok()?
            .strip_suffix('\n')?
            .split('\n')
            .collect();
        let [accepted_at, revision, files_sha256, shared_config_sha256] = lines[..] else {
            return None;
        };
        Some(Self {
            accepted_at: accepted_at.parse().ok()?,
            revision: name_of_a_commit(revision)?,
            files_sha256: sha256(files_sha256)?,
            shared_config_sha256: match shared_config_sha256 {
                NO_SHARED_CONFIG => None,
                fingerprint => Some(sha256(fingerprint)?),
            },
        })
    }

    pub(super) fn as_written(&self) -> String {
        format!(
            "{}\n{}\n{}\n{}\n",
            self.accepted_at,
            self.revision,
            self.files_sha256,
            self.shared_config_sha256
                .as_deref()
                .unwrap_or(NO_SHARED_CONFIG)
        )
    }
}

fn name_of_a_commit(text: &str) -> Option<String> {
    let is_a_name = !text.is_empty() && text.bytes().all(|digit| digit.is_ascii_hexdigit());
    is_a_name.then(|| text.to_owned())
}

fn sha256(text: &str) -> Option<String> {
    Fingerprint::written_as(text).map(|fingerprint| fingerprint.to_string())
}
