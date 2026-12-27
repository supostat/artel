use std::fs::{self, File};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::thread;
use std::time::{Duration, Instant};

use artel_agents::end_process_tree;
use rustix::process::{Pid, test_kill_process};
use tempfile::TempDir;

const SHELLS_UNDER_THE_FIRST_ONE: usize = 20;
const PROCESSES_UNDER_ONE_SHELL: usize = 3;
const TREES_THAT_SHOW_A_RARE_SLIP: usize = 10;
const LONGEST_WAIT: Duration = Duration::from_secs(30);
const PAUSE_BETWEEN_LOOKS: Duration = Duration::from_millis(10);

const FIRST_SHELL: &str = "
set -m
for shell in $(seq 1 $1); do
  bash shell_with_a_command.sh &
done
wait
";

const SHELL_WITH_A_COMMAND: &str = "
trap 'echo $$ >> woken_processes' HUP
set -m
bash command.sh &
wait
";

const COMMAND: &str = "
trap 'echo $$ >> woken_processes' HUP
sleep 300 &
echo $PPID $$ $! >> started_processes
wait
";

struct TreeOfShells {
    directory: TempDir,
    first_shell: Child,
}

impl TreeOfShells {
    fn with_every_shell_and_command_in_a_group_of_its_own() -> Self {
        let directory = TempDir::new().unwrap();
        for (file, script) in [
            ("first_shell.sh", FIRST_SHELL),
            ("shell_with_a_command.sh", SHELL_WITH_A_COMMAND),
            ("command.sh", COMMAND),
        ] {
            fs::write(directory.path().join(file), script).unwrap();
        }
        let output = File::create(directory.path().join("output")).unwrap();
        let first_shell = Command::new("bash")
            .arg("first_shell.sh")
            .arg(SHELLS_UNDER_THE_FIRST_ONE.to_string())
            .current_dir(directory.path())
            .stdout(output.try_clone().unwrap())
            .stderr(output)
            .process_group(0)
            .spawn()
            .unwrap();
        let tree = Self {
            directory,
            first_shell,
        };
        wait_until("every shell to start its command", || {
            tree.started_processes().len() == SHELLS_UNDER_THE_FIRST_ONE * PROCESSES_UNDER_ONE_SHELL
        });
        tree
    }

    fn end(&mut self) {
        end_process_tree(process_id(self.first_shell.id()));
        self.first_shell.wait().unwrap();
        wait_until("every process of the tree to end", || {
            self.started_processes()
                .into_iter()
                .all(|process| test_kill_process(process).is_err())
        });
    }

    fn started_processes(&self) -> Vec<Pid> {
        self.text_of("started_processes")
            .split_whitespace()
            .map(|process| process_id(process.parse().unwrap()))
            .collect()
    }

    fn text_of(&self, file: &str) -> String {
        fs::read_to_string(self.file(file)).unwrap_or_default()
    }

    fn file(&self, name: &str) -> PathBuf {
        self.directory.path().join(name)
    }
}

fn process_id(number: u32) -> Pid {
    Pid::from_raw(i32::try_from(number).unwrap()).unwrap()
}

fn wait_until(awaited: &str, is_reached: impl Fn() -> bool) {
    let waiting_since = Instant::now();
    while !is_reached() {
        assert!(
            waiting_since.elapsed() < LONGEST_WAIT,
            "{awaited} did not happen"
        );
        thread::sleep(PAUSE_BETWEEN_LOOKS);
    }
}

#[test]
fn no_shell_sees_its_command_stop_and_writes_about_it() {
    for _ in 0..TREES_THAT_SHOW_A_RARE_SLIP {
        let mut tree = TreeOfShells::with_every_shell_and_command_in_a_group_of_its_own();

        tree.end();

        assert_eq!(tree.text_of("output"), "");
    }
}

#[test]
fn no_stopped_process_is_woken_by_the_end_of_its_parent() {
    for _ in 0..TREES_THAT_SHOW_A_RARE_SLIP {
        let mut tree = TreeOfShells::with_every_shell_and_command_in_a_group_of_its_own();

        tree.end();

        assert_eq!(tree.text_of("woken_processes"), "");
    }
}
