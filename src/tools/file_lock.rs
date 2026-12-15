use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::Path;

#[derive(Debug)]
pub enum LockError {
    Busy,
    Io(io::Error),
}
impl std::fmt::Display for LockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Busy => write!(f, "LOCK_BUSY"),
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}
impl std::error::Error for LockError {}

pub struct FileLock {
    file: File,
}
impl FileLock {
    pub fn try_acquire(path: &Path) -> Result<Self, LockError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(LockError::Io)?;
        }
        let mut opts = OpenOptions::new();
        opts.read(true).write(true).create(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let file = opts.open(path).map_err(LockError::Io)?;
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            lock_descriptor(file.as_raw_fd())?;
        }
        Ok(Self { file })
    }
}

#[cfg(unix)]
fn lock_descriptor(fd: std::os::fd::RawFd) -> Result<(), LockError> {
    // SAFETY: callers pass the descriptor owned by an open File; the test also verifies EBADF handling.
    let rc = unsafe { libc::flock(fd, libc::LOCK_EX | libc::LOCK_NB) };
    if rc == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    if error.kind() == io::ErrorKind::WouldBlock {
        Err(LockError::Busy)
    } else {
        Err(LockError::Io(error))
    }
}
impl Drop for FileLock {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd; // SAFETY: descriptor is owned by self.file.
            unsafe {
                libc::flock(self.file.as_raw_fd(), libc::LOCK_UN);
            }
        }
    }
}

#[cfg(test)]
mod test;
