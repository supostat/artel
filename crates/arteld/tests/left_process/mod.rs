#![allow(dead_code)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use artel_proto::PROTOCOL_VERSION;
use serde_json::{Value, json};

use crate::daemon_stage::{DaemonStage, write};
use crate::killed_keeper::{has_ended, kill};
use crate::task_stage::wait_until;

const LEAVE_A_PROCESS: &str = r#"stage=$(cd "$(dirname "$0")/.." && pwd)
perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV' "$stage/programs/left-process" "$stage/$1" \
    < /dev/null > /dev/null 2>&1 &
until test -s "$stage/$1.pid"; do sleep 0.01; done"#;

const LEFT_PROCESS: &str = r#"mkfifo "$1.turn"
sleep 600 &
echo $! > "$1.child.pid"
echo $$ > "$1.pid"
read -r turn < "$1.turn"
. "$1.commands"
wait"#;

const ASK_ARTELD: &str = r#"perl -MIO::Socket::UNIX -e '
  my ($socket, @lines) = @ARGV;
  my $daemon = IO::Socket::UNIX->new(Peer => $socket) or die "no connection: $!";
  my $answer;
  for my $line (@lines) {
    print $daemon "$line\n";
    $answer = <$daemon>;
  }
  print $answer;
'"#;

pub struct LeftProcess {
    pub pid: u32,
    pub child: u32,
    files: PathBuf,
}

impl LeftProcess {
    pub fn command_that_leaves(name: &str) -> String {
        format!("leave-a-process {name}")
    }

    pub fn write_the_programs(stage: &DaemonStage) {
        stage.write_program("leave-a-process", LEAVE_A_PROCESS);
        stage.write_program("left-process", LEFT_PROCESS);
    }

    pub fn left_by_somebody_as_nice_as_can_be(stage: &DaemonStage) -> Self {
        let name = "by-somebody";
        let status = Command::new("nice")
            .args(["-n", "19"])
            .arg(stage.root().join("programs/leave-a-process"))
            .arg(name)
            .status()
            .unwrap();
        assert!(status.success());
        Self::left_on(stage, name)
    }

    pub fn left_on(stage: &DaemonStage, name: &str) -> Self {
        let files = stage.root().join(name);
        wait_until("the process that is left", || {
            fs::read_to_string(files.with_extension("pid"))
                .is_ok_and(|written| written.ends_with('\n'))
        });
        let pid_in = |extension: &str| {
            fs::read_to_string(files.with_extension(extension))
                .unwrap()
                .trim()
                .parse()
                .unwrap()
        };
        Self {
            pid: pid_in("pid"),
            child: pid_in("child.pid"),
            files,
        }
    }

    pub fn runs(&self) -> bool {
        !has_ended(self.pid)
    }

    pub fn has_ended_with_its_child(&self) -> bool {
        has_ended(self.pid) && has_ended(self.child)
    }

    pub fn end(&self) {
        for pid in [self.pid, self.child] {
            if !has_ended(pid) {
                kill(pid);
            }
        }
        wait_until("the end of the left process", || {
            self.has_ended_with_its_child()
        });
    }

    pub fn perform(&self, commands: &str) {
        write(&self.files.with_extension("commands"), commands);
        write(&self.files.with_extension("turn"), "\n");
    }

    pub fn error_answered_by_arteld(&self, stage: &DaemonStage) -> Value {
        let hello = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "hello",
            "params": {"protocol_version": PROTOCOL_VERSION},
        });
        let list = json!({"jsonrpc": "2.0", "id": 2, "method": "task.list"});
        let answer = self.files.with_extension("answer");
        self.perform(&format!(
            "{ASK_ARTELD} '{socket}' '{hello}' '{list}' > '{answer}'\n",
            socket = stage.operator_socket().display(),
            answer = answer.display(),
        ));
        wait_until("the answer of arteld to the left process", || {
            fs::read_to_string(&answer).is_ok_and(|written| written.ends_with('\n'))
        });
        let answered: Value = serde_json::from_slice(&fs::read(&answer).unwrap()).unwrap();
        answered["error"].clone()
    }
}

impl Drop for LeftProcess {
    fn drop(&mut self) {
        self.end();
    }
}
