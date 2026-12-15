use super::{write_atomic_0600, NEXT_TEMP};
use std::{
    fs,
    time::{SystemTime, UNIX_EPOCH},
};

fn temp_dir() -> std::path::PathBuf {
    let p = std::env::temp_dir().join(format!(
        "xdog-af-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&p).unwrap();
    p
}

#[test]
fn write_atomic_0600_replaces_and_sets_mode() {
    let dir = temp_dir();
    let path = dir.join("nested/post.md");
    write_atomic_0600(&path, b"first").unwrap();
    write_atomic_0600(&path, b"second").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"second");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn reports_parent_and_rename_failures_without_leaving_temporary_files() {
    let root = temp_dir();
    let blocker = root.join("not-a-directory");
    fs::write(&blocker, b"file").unwrap();
    let parent_error = write_atomic_0600(&blocker.join("child"), b"data").unwrap_err();
    assert!(matches!(
        parent_error.kind(),
        std::io::ErrorKind::NotADirectory | std::io::ErrorKind::AlreadyExists
    ));

    let directory_target = root.join("existing-directory");
    fs::create_dir(&directory_target).unwrap();
    assert!(write_atomic_0600(&directory_target, b"replacement").is_err());
    let leftovers: Vec<_> = fs::read_dir(&root)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.ends_with(".tmp"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "temporary files remain: {leftovers:?}"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn writes_in_current_directory_when_destination_has_no_parent_component() {
    let name = format!("xdog-atomic-current-{}", std::process::id());
    let path = std::path::Path::new(&name);
    write_atomic_0600(path, b"current-dir").unwrap();
    assert_eq!(fs::read(path).unwrap(), b"current-dir");
    fs::remove_file(path).unwrap();
}

#[test]
fn retries_name_collisions_and_stops_after_bounded_attempts() {
    let dir = temp_dir();
    let destination = dir.join("collision.md");
    let start = NEXT_TEMP.load(std::sync::atomic::Ordering::Relaxed);
    for index in start..start + 256 {
        fs::write(
            dir.join(format!(
                ".collision.md.{}.{}.tmp",
                std::process::id(),
                index
            )),
            b"occupied",
        )
        .unwrap();
    }
    let error = write_atomic_0600(&destination, b"new").unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::AlreadyExists);
    assert!(!destination.exists());
    fs::remove_dir_all(dir).unwrap();

    let dir = temp_dir();
    let long_name = "n".repeat(300);
    assert!(write_atomic_0600(&dir.join(long_name), b"value").is_err());
    fs::remove_dir_all(dir).unwrap();
}
