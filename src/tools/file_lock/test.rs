use super::{FileLock, LockError};
use std::{
    fs,
    time::{SystemTime, UNIX_EPOCH},
};

#[test]
fn try_acquire_exclusive_and_release_on_drop() {
    let dir = std::env::temp_dir().join(format!(
        "xdog-fl-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("lock");
    let lock = FileLock::try_acquire(&path).unwrap();
    assert!(matches!(FileLock::try_acquire(&path), Err(LockError::Busy)));
    drop(lock);
    assert!(FileLock::try_acquire(&path).is_ok());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn lock_creation_reports_io_errors_and_formats_busy_error() {
    let root = std::env::temp_dir().join(format!("xdog-fl-error-{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let blocker = root.join("file");
    fs::write(&blocker, b"not a directory").unwrap();
    assert!(matches!(
        FileLock::try_acquire(&blocker.join("lock")),
        Err(LockError::Io(_))
    ));
    assert_eq!(LockError::Busy.to_string(), "LOCK_BUSY");
    assert!(LockError::Io(std::io::Error::other("disk full"))
        .to_string()
        .contains("disk full"));
    #[cfg(unix)]
    assert!(matches!(super::lock_descriptor(-1), Err(LockError::Io(_))));
    fs::remove_dir_all(root).unwrap();
}
