use artel_proto::WrittenRemark;

use super::RemarkPlace;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remark {
    pub text: String,
    pub place: Option<RemarkPlace>,
}

impl From<&WrittenRemark> for Remark {
    fn from(written: &WrittenRemark) -> Self {
        Self {
            text: written.text.clone(),
            place: written.file.as_ref().map(|file| RemarkPlace {
                file: file.clone(),
                line: written.line,
            }),
        }
    }
}

impl From<Remark> for WrittenRemark {
    fn from(remark: Remark) -> Self {
        let (file, line) = match remark.place {
            Some(place) => (Some(place.file), place.line),
            None => (None, None),
        };
        Self {
            text: remark.text,
            file,
            line,
        }
    }
}
