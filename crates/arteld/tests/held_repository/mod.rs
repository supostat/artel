use std::fs;
use std::path::PathBuf;

use crate::daemon_stage::{git, write};
use crate::task_stage::{TaskStage, wait_until};

pub struct HeldRepository {
    directory: PathBuf,
}

impl HeldRepository {
    pub fn of(stage: &TaskStage) -> Self {
        let held = Self {
            directory: stage.root().join("held-git"),
        };
        let repository = stage.repository();
        write(&repository.join(".gitattributes"), "held.txt filter=held\n");
        stage.commit_into_repository("held.txt", "before\n");
        write(&held.file("release"), "");
        write(
            &held.file("filter.sh"),
            &format!(
                "cd '{}' || exit 1\ntouch reached\nwhile [ -e reached ] && [ ! -e release ]; do sleep 0.02; done\nexec cat\n",
                held.directory.display()
            ),
        );
        git(
            &repository,
            &[
                "config",
                "filter.held.clean",
                &format!("sh '{}'", held.file("filter.sh").display()),
            ],
        );
        write(&repository.join("held.txt"), "after!\n");
        held.hold();
        held
    }

    fn hold(&self) {
        for file in ["reached", "release"] {
            let _the_file_may_be_missing = fs::remove_file(self.file(file));
        }
    }

    pub fn wait_until_reached(&self) {
        wait_until("git status inside the check", || {
            self.file("reached").exists()
        });
    }

    pub fn release(&self) {
        write(&self.file("release"), "");
    }

    fn file(&self, name: &str) -> PathBuf {
        self.directory.join(name)
    }
}

impl Drop for HeldRepository {
    fn drop(&mut self) {
        self.release();
    }
}
