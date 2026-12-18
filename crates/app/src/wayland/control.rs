use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};

use finalsight_core::{Error, Result};

const LOCK_EX: i32 = 2;
const LOCK_NB: i32 = 4;

extern "C" {
    fn flock(fd: i32, operation: i32) -> i32;
}

pub(super) struct ControlSocket {
    path: PathBuf,
    _lock: File,
}

impl ControlSocket {
    pub(super) fn bind() -> Result<(Self, UnixDatagram)> {
        let path = socket_path()?;
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(path.with_extension("lock"))
            .map_err(socket_error)?;
        // SAFETY: The owned lock file keeps the descriptor valid for this call and the socket lifetime.
        if unsafe { flock(lock.as_raw_fd(), LOCK_EX | LOCK_NB) } != 0 {
            let error = io::Error::last_os_error();
            return Err(if error.kind() == io::ErrorKind::WouldBlock {
                Error::new("finalsight is already running for this Wayland display")
            } else {
                socket_error(error)
            });
        }

        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_socket() => {
                fs::remove_file(&path).map_err(socket_error)?
            }
            Ok(_) => {
                return Err(Error::new(
                    "The finalsight control socket path is occupied by a file",
                ))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(socket_error(error)),
        }
        let socket = UnixDatagram::bind(&path).map_err(socket_error)?;
        let control = Self { path, _lock: lock };
        socket.set_nonblocking(true).map_err(socket_error)?;
        Ok((control, socket))
    }

    pub(super) fn send(command: &[u8]) -> Result<()> {
        let address = socket_path()?;
        let socket = UnixDatagram::unbound().map_err(socket_error)?;
        socket.set_nonblocking(true).map_err(socket_error)?;
        socket.send_to(command, address).map_err(|error| {
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
            ) {
                Error::new("Start the experimental finalsight app in this Wayland session first")
            } else {
                socket_error(error)
            }
        })?;
        Ok(())
    }
}

impl Drop for ControlSocket {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

fn socket_path() -> Result<PathBuf> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| Error::new("XDG_RUNTIME_DIR is required for the Wayland control socket"))?;
    let meta = fs::symlink_metadata(&dir).map_err(socket_error)?;
    if !dir.is_absolute() || !meta.is_dir() || meta.permissions().mode() & 0o077 != 0 {
        return Err(Error::new("XDG_RUNTIME_DIR must be a private directory"));
    }
    let display = std::env::var_os("WAYLAND_DISPLAY")
        .ok_or_else(|| Error::new("WAYLAND_DISPLAY is missing"))?;
    let name = Path::new(&display)
        .file_name()
        .ok_or_else(|| Error::new("WAYLAND_DISPLAY has no socket name"))?;
    let executable = std::env::current_exe().map_err(socket_error)?;
    let mut socket = std::ffi::OsString::from(if super::is_packaged(&executable) {
        "finalsight-dev-"
    } else {
        "finalsight-"
    });
    socket.push(name);
    socket.push(".sock");
    Ok(dir.join(socket))
}

fn socket_error(error: io::Error) -> Error {
    Error::new(format!("Wayland control socket: {error}"))
}
