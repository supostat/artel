use std::fs::{self, Permissions};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use tokio::net::{UnixListener, UnixStream};

use crate::daemon_error::DaemonError;

#[cfg(target_os = "linux")]
const LONGEST_SOCKET_PATH_IN_BYTES: usize = 107;
#[cfg(not(target_os = "linux"))]
const LONGEST_SOCKET_PATH_IN_BYTES: usize = 103;

const OPEN_TO_THE_OWNER_ONLY: u32 = 0o600;

pub struct OperatorSocket {
    path: PathBuf,
    listener: UnixListener,
}

impl OperatorSocket {
    pub fn refuse_a_path_that_does_not_fit(path: &Path) -> Result<(), DaemonError> {
        let length = path.as_os_str().as_bytes().len();
        if length > LONGEST_SOCKET_PATH_IN_BYTES {
            return Err(DaemonError::SocketPathTooLong {
                socket: path.to_owned(),
                length,
                limit: LONGEST_SOCKET_PATH_IN_BYTES,
            });
        }
        Ok(())
    }

    pub fn bind(path: PathBuf) -> Result<Self, DaemonError> {
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(source) if source.kind() == io::ErrorKind::NotFound => {}
            Err(source) => return Err(DaemonError::io(&path)(source)),
        }
        let listener = UnixListener::bind(&path).map_err(DaemonError::io(&path))?;
        fs::set_permissions(&path, Permissions::from_mode(OPEN_TO_THE_OWNER_ONLY))
            .map_err(DaemonError::io(&path))?;
        Ok(Self { path, listener })
    }

    pub async fn accept(&self) -> io::Result<UnixStream> {
        let (stream, _address_of_the_client) = self.listener.accept().await?;
        Ok(stream)
    }
}

impl Drop for OperatorSocket {
    fn drop(&mut self) {
        let _socket_file_may_be_gone_already = fs::remove_file(&self.path);
    }
}
