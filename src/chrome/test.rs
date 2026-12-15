use super::*;
use std::{
    fs,
    time::{SystemTime, UNIX_EPOCH},
};
static NEXT_TEMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
fn temp() -> PathBuf {
    let p = env::temp_dir().join(format!(
        "xdog-chrome-{}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
        NEXT_TEMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    fs::create_dir_all(&p).unwrap();
    p
}
#[test]
fn resolve_binary_precedence_and_not_found() {
    let d = temp();
    let a = d.join("a");
    let b = d.join("b");
    fs::write(&a, b"fake").unwrap();
    fs::write(&b, b"fake").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for p in [&a, &b] {
            fs::set_permissions(p, fs::Permissions::from_mode(0o700)).unwrap();
        }
    }
    assert_eq!(
        resolve_chrome_binary(Some(&a), Some(b.to_str().unwrap()), "linux").unwrap(),
        a
    );
    assert_eq!(
        resolve_chrome_binary(None, Some(b.to_str().unwrap()), "linux").unwrap(),
        b
    );
    assert!(matches!(
        resolve_chrome_binary(Some(&d.join("missing")), None, "unsupported"),
        Err(ChromeError::BinaryNotFound(_))
    ));
    fs::remove_dir_all(d).unwrap();
}
#[test]
fn prepare_profile_enforces_0700_and_blocks_default() {
    let d = temp();
    let p = d.join("profile");
    prepare_profile_dir(&p).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
    if let Some(home) = env::var_os("HOME") {
        assert!(matches!(
            prepare_profile_dir(&PathBuf::from(home).join(".config/google-chrome")),
            Err(ChromeError::UnsafeProfilePath(_))
        ));
    }
    fs::remove_dir_all(d).unwrap();
}
#[test]
fn launch_args_enforce_pipe_and_no_tcp_port() {
    let d = temp();
    for mode in [ChromeMode::Headless, ChromeMode::Xvfb, ChromeMode::Login] {
        let a = launch_args(&ChromeConfig {
            binary: None,
            profile_dir: d.join("p"),
            mode,
            initial_url: None,
        });
        assert!(a.contains(&"--remote-debugging-pipe".into()));
        assert!(a.iter().any(|s| s.starts_with("--user-data-dir=")));
        assert!(!a.iter().any(|s| s.contains("--remote-debugging-port")));
        if mode == ChromeMode::Headless {
            assert!(a.contains(&"--headless=new".into()));
        } else {
            assert!(!a.contains(&"--headless=new".into()));
        }
    }
    fs::remove_dir_all(d).unwrap();
}
#[cfg(unix)]
#[test]
fn spawn_fd_pipe_and_reap_on_drop() {
    use std::io::Read;
    let d = temp();
    let script = d.join("fake-chrome");
    fs::write(
        &script,
        b"#!/bin/bash\nIFS= read -r data <&3\nprintf 'ok\\000' >&4\nexit 0\n",
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let mut p = spawn_chrome(&ChromeConfig {
        binary: Some(script),
        profile_dir: d.join("isolated"),
        mode: ChromeMode::Headless,
        initial_url: None,
    })
    .unwrap();
    use std::io::Write;
    p.cdp_writer.as_mut().unwrap().write_all(b"ping\n").unwrap();
    let mut out = [0; 3];
    p.cdp_reader.as_mut().unwrap().read_exact(&mut out).unwrap();
    assert_eq!(&out, b"ok\0");
    p.shutdown();
    assert!(p.child.is_none());
    fs::remove_dir_all(d).unwrap();
}
