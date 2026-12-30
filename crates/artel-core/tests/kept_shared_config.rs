mod data_on_disk;

use std::fs;
use std::path::PathBuf;

use artel_core::settings::{KeptSharedConfig, SharedConfig};
use artel_core::unaccepted_files::UnacceptedFiles;
use data_on_disk::DataOnDisk;

struct SharedConfigOnDisk {
    data: DataOnDisk,
    directory: PathBuf,
}

impl SharedConfigOnDisk {
    fn accepted_with(text: &str) -> (Self, SharedConfig) {
        let data = DataOnDisk::initialize();
        let directory = data.data_directory.root().parent().unwrap().to_owned();
        let on_disk = Self { data, directory };
        let accepted = on_disk.changed_to(text);
        on_disk.kept().keep(&accepted).unwrap();
        (on_disk, accepted)
    }

    fn changed_to(&self, text: &str) -> SharedConfig {
        fs::write(self.directory.join("config.toml"), text).unwrap();
        SharedConfig::on_the_disk(&self.directory)
    }

    fn kept(&self) -> KeptSharedConfig<'_> {
        KeptSharedConfig::in_the(&self.data.data_directory)
    }

    fn refusal(&self, accepted: &SharedConfig, on_the_disk: &SharedConfig) -> String {
        self.kept()
            .recorded_as(accepted.sha256().as_deref(), on_the_disk)
            .unwrap_err()
            .to_string()
    }
}

#[test]
fn accepted_text_is_read_back_after_the_file_changed() {
    let (on_disk, accepted) = SharedConfigOnDisk::accepted_with("# accepted\n");

    let changed = on_disk.changed_to("# changed\n");
    let read = on_disk
        .kept()
        .recorded_as(accepted.sha256().as_deref(), &changed)
        .unwrap();

    assert_eq!(read, accepted);
}

#[test]
fn file_that_stayed_as_it_was_accepted_is_read_without_git() {
    let (on_disk, accepted) = SharedConfigOnDisk::accepted_with("# accepted\n");
    on_disk
        .data
        .git(&["update-ref", "-d", "refs/artel/shared-config"]);

    let read = on_disk
        .kept()
        .recorded_as(accepted.sha256().as_deref(), &accepted)
        .unwrap();

    assert_eq!(read, accepted);
}

#[test]
fn file_that_was_accepted_as_missing_is_read_as_missing_after_it_appeared() {
    let (on_disk, appeared) = SharedConfigOnDisk::accepted_with("# appeared\n");

    let read = on_disk.kept().recorded_as(None, &appeared).unwrap();

    assert_eq!(read.file(), appeared.file());
    assert_eq!(read.text().unwrap(), None);
}

#[test]
fn text_that_somebody_else_put_into_git_is_not_the_accepted_one() {
    let (on_disk, accepted) = SharedConfigOnDisk::accepted_with("# accepted\n");
    let changed = on_disk.changed_to("# changed\n");
    on_disk.kept().keep(&changed).unwrap();

    assert_eq!(
        on_disk.refusal(&accepted, &changed),
        format!(
            "the content of {} kept in git is not the accepted one",
            changed.file().display()
        )
    );
}

#[test]
fn accepted_text_that_git_does_not_keep_is_lost() {
    let (on_disk, accepted) = SharedConfigOnDisk::accepted_with("# accepted\n");
    let changed = on_disk.changed_to("# changed\n");
    on_disk
        .data
        .git(&["update-ref", "-d", "refs/artel/shared-config"]);

    let refusal = on_disk.refusal(&accepted, &changed);

    assert!(
        refusal.starts_with(&format!(
            "the accepted text of {} is lost: ",
            changed.file().display()
        )),
        "{refusal}"
    );
}

#[test]
fn lost_text_is_asked_about_even_when_the_file_is_gone_too() {
    let (on_disk, accepted) = SharedConfigOnDisk::accepted_with("# accepted\n");
    fs::remove_file(accepted.file()).unwrap();
    let lost = SharedConfig::lost(accepted.file(), "the reason".to_owned());

    let found = UnacceptedFiles::found_beside(&lost, &on_disk.data.accepted_files())
        .unwrap()
        .unwrap();

    assert!(found.change_the_shared_config());
    assert_eq!(found.names(), [accepted.file().to_str().unwrap()]);
}
