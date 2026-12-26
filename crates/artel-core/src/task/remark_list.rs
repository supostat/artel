use super::Remark;

pub fn remark_list(remarks: &[Remark]) -> String {
    let mut text = "Remarks:".to_owned();
    for (remark, ordinal) in remarks.iter().zip(1..) {
        let ordinal: usize = ordinal;
        text.push_str(&format!("\n{ordinal}. {}", remark_text(remark)));
    }
    text
}

fn remark_text(remark: &Remark) -> String {
    match &remark.place {
        Some(place) => match place.line {
            Some(line) => format!("{}:{line}: {}", place.file, remark.text),
            None => format!("{}: {}", place.file, remark.text),
        },
        None => remark.text.clone(),
    }
}
