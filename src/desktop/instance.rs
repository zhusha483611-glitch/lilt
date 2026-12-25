//! Unix single-instance advisory lock. Other platforms remain explicitly
//! unsupported until their native process-lock adapter is available.

use std::path::Path;
#[cfg(unix)]
use std::{fs::File, os::fd::AsRawFd};

#[derive(Debug)]
pub enum InstanceLockError {
    Unsupported,
    Io(std::io::Error),
}

impl std::fmt::Display for InstanceLockError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => formatter.write_str("当前平台尚未实现单实例锁"),
            Self::Io(error) => std::fmt::Display::fmt(error, formatter),
        }
    }
}

impl std::error::Error for InstanceLockError {}

impl From<std::io::Error> for InstanceLockError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

#[derive(Debug, Eq, PartialEq)]
pub enum PlatformLockSupport {
    Unix,
    Unsupported,
}

#[cfg(unix)]
pub struct InstanceLock {
    _file: File,
}

#[cfg(not(unix))]
pub struct InstanceLock;

pub enum InstanceLockResult {
    Acquired(InstanceLock),
    AlreadyRunning,
}

pub fn platform_lock_support() -> PlatformLockSupport {
    #[cfg(unix)]
    {
        PlatformLockSupport::Unix
    }
    #[cfg(not(unix))]
    PlatformLockSupport::Unsupported
}

/// Acquire a non-blocking advisory lock. The file remains as a reusable lock
/// target; the OS releases the lock when the owning process closes its handle.
#[cfg(unix)]
pub fn acquire(path: impl AsRef<Path>) -> Result<InstanceLockResult, InstanceLockError> {
    use std::fs::OpenOptions;

    unsafe extern "C" {
        fn flock(fd: i32, operation: i32) -> i32;
    }

    const LOCK_EX: i32 = 2;
    const LOCK_NB: i32 = 4;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    let result = unsafe { flock(file.as_raw_fd(), LOCK_EX | LOCK_NB) };
    if result == 0 {
        return Ok(InstanceLockResult::Acquired(InstanceLock { _file: file }));
    }
    let error = std::io::Error::last_os_error();
    if matches!(error.raw_os_error(), Some(11) | Some(35)) {
        return Ok(InstanceLockResult::AlreadyRunning);
    }
    Err(error.into())
}

#[cfg(not(unix))]
pub fn acquire(_path: impl AsRef<Path>) -> Result<InstanceLockResult, InstanceLockError> {
    Err(InstanceLockError::Unsupported)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_live_lock_excludes_a_second_open_and_releases_on_drop() {
        let path =
            std::env::temp_dir().join(format!("sollin-instance-lock-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let first = acquire(&path).unwrap();
        assert!(matches!(&first, InstanceLockResult::Acquired(_)));
        assert!(matches!(
            acquire(&path).unwrap(),
            InstanceLockResult::AlreadyRunning
        ));
        drop(first);
        let second = acquire(&path).unwrap();
        assert!(matches!(&second, InstanceLockResult::Acquired(_)));
        drop(second);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn platform_support_matches_the_implemented_adapter() {
        #[cfg(unix)]
        assert_eq!(platform_lock_support(), PlatformLockSupport::Unix);
        #[cfg(not(unix))]
        assert_eq!(platform_lock_support(), PlatformLockSupport::Unsupported);
    }
}
