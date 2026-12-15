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
