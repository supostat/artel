mod demo_repository;

use std::collections::BTreeMap;
use std::fs;

use demo_repository::{DemoRepository, commit_everything, write};

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

fn first_files_with(repository: &DemoRepository, sought: &[&str]) -> BTreeMap<String, String> {
    repository
        .copies("")
        .checked_commit()
        .unwrap()
        .first_files_with_the_words(&words(sought))
        .unwrap()
}

fn files_by_words(expected: &[(&str, &str)]) -> BTreeMap<String, String> {
    expected
        .iter()
        .map(|&(word, file)| (word.to_owned(), file.to_owned()))
        .collect()
}

#[test]
fn first_file_that_names_each_word_is_found() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    write(
        &main_copy.join("app/queue.rb"),
        "ENV.fetch('QUEUE_URL') || ENV['DATABASE_URL']\n",
    );
    write(&main_copy.join("config/db.yml"), "url: $DATABASE_URL\n");
    write(&main_copy.join("zeta.sh"), "echo \"$QUEUE_URL\"\n");
    commit_everything(&main_copy, "Read the variables");

    assert_eq!(
        first_files_with(&repository, &["DATABASE_URL", "QUEUE_URL", "CACHE_URL"]),
        files_by_words(&[
            ("DATABASE_URL", "app/queue.rb"),
            ("QUEUE_URL", "app/queue.rb"),
        ])
    );
    assert!(first_files_with(&repository, &[]).is_empty());
}

#[test]
fn part_of_a_word_another_case_and_a_list_of_ignored_files_do_not_count() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    write(
        &main_copy.join("app.rb"),
        "MY_DATABASE_URL DATABASE_URLS DATABASE_URL2 database_url\n",
    );
    for list_of_ignored_files in [".gitignore", ".dockerignore", "web/.gitignore"] {
        write(&main_copy.join(list_of_ignored_files), "DATABASE_URL\n");
    }
    commit_everything(&main_copy, "Name everything but the variable");

    assert!(first_files_with(&repository, &["DATABASE_URL"]).is_empty());
}

#[test]
fn only_texts_of_the_commit_are_searched() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    fs::write(main_copy.join("image.bin"), b"\0DATABASE_URL\0").unwrap();
    commit_everything(&main_copy, "Add an image");
    write(&main_copy.join("not-committed.rb"), "DATABASE_URL\n");

    assert!(first_files_with(&repository, &["DATABASE_URL"]).is_empty());
}

#[test]
fn word_with_signs_of_a_pattern_is_taken_literally() {
    let repository = DemoRepository::new();
    let main_copy = repository.main_copy();
    write(&main_copy.join("one.txt"), "npmXconfig\n");
    write(&main_copy.join("two.txt"), "npm.config\n");
    commit_everything(&main_copy, "Add both");

    assert_eq!(
        first_files_with(&repository, &["npm.config", "-e"]),
        files_by_words(&[("npm.config", "two.txt")])
    );
}
