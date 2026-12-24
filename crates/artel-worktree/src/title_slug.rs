const LENGTH_LIMIT: usize = 60;

pub(crate) fn slug_of(title: &str) -> String {
    let title_in_latin: String = title
        .chars()
        .flat_map(char::to_lowercase)
        .map(|letter| match latin_of_russian(letter) {
            Some(latin) => latin.to_owned(),
            None => letter.to_string(),
        })
        .collect();
    let mut slug = title_in_latin
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    slug.truncate(LENGTH_LIMIT);
    slug.trim_end_matches('-').to_owned()
}

fn latin_of_russian(letter: char) -> Option<&'static str> {
    Some(match letter {
        'а' => "a",
        'б' => "b",
        'в' => "v",
        'г' => "g",
        'д' => "d",
        'е' => "e",
        'ё' => "e",
        'ж' => "zh",
        'з' => "z",
        'и' => "i",
        'й' => "y",
        'к' => "k",
        'л' => "l",
        'м' => "m",
        'н' => "n",
        'о' => "o",
        'п' => "p",
        'р' => "r",
        'с' => "s",
        'т' => "t",
        'у' => "u",
        'ф' => "f",
        'х' => "h",
        'ц' => "ts",
        'ч' => "ch",
        'ш' => "sh",
        'щ' => "shch",
        'ъ' => "",
        'ы' => "y",
        'ь' => "",
        'э' => "e",
        'ю' => "yu",
        'я' => "ya",
        _ => return None,
    })
}
