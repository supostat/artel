use super::chain::Chain;
use super::written_event::{WrittenEvent, whole_line};

pub(super) struct JournalEnd {
    pub(super) last_sequence_number: u64,
    pub(super) chain: Chain,
    pub(super) last_write: Vec<WrittenEvent>,
}

impl JournalEnd {
    pub(super) fn as_text(chain: Chain, last_write: &[WrittenEvent]) -> String {
        let last_sequence_number = number_of_the_last(last_write);
        let records: String = last_write
            .iter()
            .map(WrittenEvent::record_of_the_ledger)
            .collect();
        format!("{last_sequence_number} {chain}\n{records}")
    }

    pub(super) fn written_in(content: &[u8]) -> Option<Self> {
        let mut lines = content.split_inclusive(|byte| *byte == b'\n');
        let (number, chain) = whole_line(lines.next()?)?.split_once(' ')?;
        let last_write: Vec<WrittenEvent> = lines
            .map(|record| {
                whole_line(record)?;
                WrittenEvent::read_from_the_ledger(record)
            })
            .collect::<Option<_>>()?;
        let last_sequence_number = number.parse().ok()?;
        (last_sequence_number == number_of_the_last(&last_write)).then_some(Self {
            last_sequence_number,
            chain: Chain::written_as(chain)?,
            last_write,
        })
    }
}

fn number_of_the_last(last_write: &[WrittenEvent]) -> u64 {
    last_write
        .last()
        .map_or(0, |written| written.event.sequence_number)
}
