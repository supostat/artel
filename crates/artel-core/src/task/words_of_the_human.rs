use artel_proto::BodyReference;

use super::QuestionAnswer;

pub(super) fn words_of_the_human<ReadError>(
    answers: &[QuestionAnswer],
    messages: &[BodyReference],
    read_body: impl Fn(&BodyReference) -> Result<Vec<u8>, ReadError>,
) -> Result<Vec<String>, ReadError> {
    let mut words: Vec<String> = answers
        .iter()
        .map(|answer| {
            format!(
                "The human answered your question \"{}\": {}",
                answer.question, answer.answer
            )
        })
        .collect();
    for message in messages {
        words.push(String::from_utf8_lossy(&read_body(message)?).into_owned());
    }
    Ok(words)
}
