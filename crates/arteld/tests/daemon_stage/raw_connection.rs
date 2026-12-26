use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;

use artel_proto::PROTOCOL_VERSION;
use serde_json::{Value, json};

use super::{DaemonStage, LONGEST_WAIT};

pub const REFUSED: i64 = -32000;

pub struct RawConnection {
    lines_of_the_daemon: BufReader<UnixStream>,
    to_the_daemon: UnixStream,
}

impl RawConnection {
    pub fn open(stage: &DaemonStage) -> Self {
        let stream = UnixStream::connect(stage.operator_socket()).unwrap();
        stream.set_read_timeout(Some(LONGEST_WAIT)).unwrap();
        Self {
            lines_of_the_daemon: BufReader::new(stream.try_clone().unwrap()),
            to_the_daemon: stream,
        }
    }

    pub fn greeted(stage: &DaemonStage) -> Self {
        let mut connection = Self::open(stage);
        connection.answer_to(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "hello",
            "params": {"protocol_version": PROTOCOL_VERSION},
        }));
        connection
    }

    pub fn answer_to(&mut self, request: Value) -> Value {
        writeln!(self.to_the_daemon, "{request}").unwrap();
        let mut line = String::new();
        self.lines_of_the_daemon.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }
}
