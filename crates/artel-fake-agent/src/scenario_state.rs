use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use agent_client_protocol::v1::schema::{SessionId, SessionUpdate};

const SESSION_PREFIX: &str = "session-";

#[derive(Debug)]
pub struct ScenarioState {
    directory: PathBuf,
}

impl ScenarioState {
    pub fn open(directory: &Path) -> io::Result<Self> {
        fs::create_dir_all(directory)?;
        Ok(Self {
            directory: directory.to_owned(),
        })
    }

    pub fn turns_taken(&self) -> io::Result<u64> {
        let mut taken = 0;
        while self.prompt_file(taken + 1).try_exists()? {
            taken += 1;
        }
        Ok(taken)
    }

    pub fn prompt_of(&self, turn: u64) -> io::Result<String> {
        fs::read_to_string(self.prompt_file(turn))
    }

    pub fn mismatch_of(&self, turn: u64) -> io::Result<Option<String>> {
        read_if_present(&self.mismatch_file(turn))
    }

    pub fn modes_set(&self) -> io::Result<Vec<String>> {
        let set = read_if_present(&self.modes_file())?;
        Ok(set
            .iter()
            .flat_map(|modes| modes.lines())
            .map(str::to_owned)
            .collect())
    }

    pub(crate) fn record_mode(&self, mode: &str) -> io::Result<()> {
        let mut file = OpenOptions::new()
            .append(true)
            .create(true)
            .open(self.modes_file())?;
        writeln!(file, "{mode}")
    }

    pub(crate) fn take_turn(&self, prompt: &str) -> io::Result<u64> {
        let (turn, mut file) = self.claim_next(|turn| self.prompt_file(turn))?;
        file.write_all(prompt.as_bytes())?;
        Ok(turn)
    }

    pub(crate) fn record_mismatch(&self, turn: u64, mismatch: &str) -> io::Result<()> {
        fs::write(self.mismatch_file(turn), mismatch)
    }

    pub(crate) fn open_session(&self) -> io::Result<SessionId> {
        let (number, _) = self.claim_next(|number| self.history_file(number))?;
        Ok(SessionId::new(format!("{SESSION_PREFIX}{number}")))
    }

    pub(crate) fn remember(&self, session: &SessionId, update: &SessionUpdate) -> io::Result<()> {
        let Some(number) = session_number(session) else {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("session {session} was not opened by this agent"),
            ));
        };
        let mut line = serde_json::to_string(update).map_err(io::Error::other)?;
        line.push('\n');
        OpenOptions::new()
            .append(true)
            .open(self.history_file(number))?
            .write_all(line.as_bytes())
    }

    pub(crate) fn history_of(&self, session: &SessionId) -> io::Result<Option<Vec<SessionUpdate>>> {
        let Some(number) = session_number(session) else {
            return Ok(None);
        };
        let Some(history) = read_if_present(&self.history_file(number))? else {
            return Ok(None);
        };
        history
            .lines()
            .map(|line| serde_json::from_str(line).map_err(io::Error::other))
            .collect::<io::Result<Vec<_>>>()
            .map(Some)
    }

    fn claim_next(&self, file_of: impl Fn(u64) -> PathBuf) -> io::Result<(u64, File)> {
        let mut number = 1;
        loop {
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(file_of(number))
            {
                Ok(file) => return Ok((number, file)),
                Err(taken) if taken.kind() == io::ErrorKind::AlreadyExists => number += 1,
                Err(failure) => return Err(failure),
            }
        }
    }

    fn modes_file(&self) -> PathBuf {
        self.directory.join("modes-set")
    }

    fn prompt_file(&self, turn: u64) -> PathBuf {
        self.directory.join(format!("turn-{turn}.prompt"))
    }

    fn mismatch_file(&self, turn: u64) -> PathBuf {
        self.directory.join(format!("turn-{turn}.mismatch"))
    }

    fn history_file(&self, session_number: u64) -> PathBuf {
        self.directory
            .join(format!("{SESSION_PREFIX}{session_number}.history"))
    }
}

fn session_number(session: &SessionId) -> Option<u64> {
    let number = session.0.strip_prefix(SESSION_PREFIX)?.parse().ok()?;
    (*session.0 == format!("{SESSION_PREFIX}{number}")).then_some(number)
}

fn read_if_present(file: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(file) {
        Ok(text) => Ok(Some(text)),
        Err(absent) if absent.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(failure) => Err(failure),
    }
}
