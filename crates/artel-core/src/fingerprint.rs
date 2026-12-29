use std::fmt::{self, Display, Formatter};

use sha2::{Digest, Sha256};

const LENGTH_IN_BYTES: usize = 32;
const LENGTH_OF_A_NUMBER_IN_BYTES: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Fingerprint([u8; LENGTH_IN_BYTES]);

impl Fingerprint {
    pub(crate) fn of(content: &[u8]) -> Self {
        Self::from(Sha256::new_with_prefix(content))
    }

    pub(crate) fn written_as(text: &str) -> Option<Self> {
        let digits = text.as_bytes();
        let is_as_it_is_displayed = digits.len() == 2 * LENGTH_IN_BYTES
            && digits
                .iter()
                .all(|digit| matches!(digit, b'0'..=b'9' | b'a'..=b'f'));
        if !is_as_it_is_displayed {
            return None;
        }
        let mut bytes = [0; LENGTH_IN_BYTES];
        for (byte, position) in bytes.iter_mut().zip((0..text.len()).step_by(2)) {
            *byte = u8::from_str_radix(&text[position..position + 2], 16).ok()?;
        }
        Some(Self(bytes))
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        &self.0
    }

    pub(crate) fn exact_in_every_json_reader(&self) -> u64 {
        self.0[..LENGTH_OF_A_NUMBER_IN_BYTES]
            .iter()
            .fold(0, |number, byte| (number << 8) | u64::from(*byte))
    }
}

impl From<Sha256> for Fingerprint {
    fn from(hasher: Sha256) -> Self {
        Self(hasher.finalize().into())
    }
}

impl Display for Fingerprint {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        self.0
            .iter()
            .try_for_each(|byte| write!(formatter, "{byte:02x}"))
    }
}
