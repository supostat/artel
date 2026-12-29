use artel_proto::{BodyReference, Event, EventKind};

pub struct ForeignFinding {
    pub number: u64,
    pub foreign_lines: Option<BodyReference>,
    file: String,
    foreign: u64,
    returned: u64,
    lost: Vec<u64>,
    unverified: Option<u64>,
}

impl ForeignFinding {
    pub fn told_by(event: &Event) -> Option<Self> {
        let EventKind::ForeignLinesFound {
            file,
            foreign,
            returned,
            lost,
            unverified,
        } = &event.occurrence.kind
        else {
            return None;
        };
        Some(Self {
            number: event.sequence_number,
            foreign_lines: event.body.clone(),
            file: file.clone(),
            foreign: *foreign,
            returned: *returned,
            lost: lost.clone(),
            unverified: *unverified,
        })
    }

    pub fn summary(&self) -> String {
        let mut found = Vec::new();
        if self.foreign > 0 {
            found.push(format!("{} foreign taken out", self.foreign));
        }
        if self.returned > 0 {
            found.push(format!("{} returned from the ledger", self.returned));
        }
        if !self.lost.is_empty() {
            let lost: Vec<String> = self.lost.iter().map(u64::to_string).collect();
            found.push(format!("lost for good: event {}", lost.join(", ")));
        }
        if let Some(unverified) = self.unverified {
            found.push(format!(
                "the ledger is gone, lines accepted without a check: {unverified}"
            ));
        }
        format!("event {}, {}: {}", self.number, self.file, found.join("; "))
    }
}
