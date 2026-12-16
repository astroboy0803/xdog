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
    assert_eq!(platform_name(true), "macos");
    assert_eq!(platform_name(false), "linux");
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
    assert_eq!(configured_binary(Some(&a), None, "linux").unwrap(), a);
    assert_eq!(
        configured_binary(None, Some(b.to_str().unwrap()), "linux").unwrap(),
        b
    );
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
    for mode in [
        ChromeMode::Headless,
        ChromeMode::Headed,
        ChromeMode::Xvfb,
        ChromeMode::Login,
    ] {
        let a = launch_args(&ChromeConfig {
            binary: None,
            profile_dir: d.join("p"),
            mode,
            initial_url: Some("https://x.com/i/flow/login".into()),
        });
        assert!(a.iter().any(|s| s.starts_with("--user-data-dir=")));
        assert!(!a.iter().any(|s| s.contains("--remote-debugging-port")));
        if mode == ChromeMode::Login {
            assert!(!a.contains(&"--remote-debugging-pipe".into()));
            assert!(!a.contains(&"--disable-sync".into()));
            assert!(!a.contains(&"--headless=new".into()));
            assert!(a.contains(&"--no-first-run".into()));
            assert!(a.contains(&"--no-default-browser-check".into()));
            assert!(a.contains(&"https://x.com/i/flow/login".into()));
        } else {
            assert!(a.contains(&"--remote-debugging-pipe".into()));
            assert!(a.contains(&"--disable-sync".into()));
        }
        if mode == ChromeMode::Headless {
            assert!(a.contains(&"--headless=new".into()));
        } else {
            assert!(!a.contains(&"--headless=new".into()));
        }
        if mode == ChromeMode::Headed {
            assert!(a.contains(&"--remote-debugging-pipe".into()));
            assert!(a.contains(&"--disable-sync".into()));
            assert!(!a
                .iter()
                .any(|arg| arg.contains("UserAgent") || arg.contains("user-agent")));
        }
    }
    fs::remove_dir_all(d).unwrap();
}

#[cfg(unix)]
#[test]
fn headed_mode_spawns_original_chrome_with_fd_pipe() {
    use std::io::Read;
    use std::os::unix::fs::PermissionsExt;

    let d = temp();
    let script = d.join("fake-headed-chrome");
    fs::write(&script, b"#!/bin/sh\nprintf 'headed\\000' >&4\nsleep 0.1\n").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let config = ChromeConfig {
        binary: Some(script),
        profile_dir: d.join("headed-profile"),
        mode: ChromeMode::Headed,
        initial_url: None,
    };
    let mut process = spawn_chrome(&config).unwrap();
    let mut reader = process.cdp_reader.take().unwrap();
    let mut frame = [0u8; 7];
    reader.read_exact(&mut frame).unwrap();
    assert_eq!(&frame, b"headed\0");
    process.shutdown();
    fs::remove_dir_all(d).unwrap();
}

#[cfg(unix)]
#[test]
fn login_mode_spawns_clean_chrome_without_cdp_file_descriptors() {
    let d = temp();
    let script = d.join("fake-login-chrome");
    let args_path = d.join("captured-args");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n",
            args_path.display()
        ),
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let mut process = spawn_chrome(&ChromeConfig {
        binary: Some(script),
        profile_dir: d.join("isolated-login-profile"),
        mode: ChromeMode::Login,
        initial_url: Some("https://x.com/i/flow/login".into()),
    })
    .unwrap();
    assert!(process.cdp_writer.is_none());
    assert!(process.cdp_reader.is_none());
    process.child.as_mut().unwrap().wait().unwrap();
    process.shutdown();

    let args = fs::read_to_string(args_path).unwrap();
    for expected in [
        "--no-first-run",
        "--no-default-browser-check",
        "--user-data-dir=",
        "https://x.com/i/flow/login",
    ] {
        assert!(args.contains(expected), "missing {expected}: {args}");
    }
    for forbidden in [
        "--remote-debugging-pipe",
        "--remote-debugging-port",
        "--disable-sync",
        "--headless",
    ] {
        assert!(!args.contains(forbidden), "unexpected {forbidden}: {args}");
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

#[cfg(unix)]
#[test]
fn xvfb_wrapper_launches_the_supplied_fake_binary_and_preserves_fd_pipe() {
    use std::io::{Read, Write};
    let d = temp();
    let fake_chrome = d.join("fake-chrome");
    let xvfb = d.join("fake-xvfb-run");
    fs::write(
        &fake_chrome,
        b"#!/bin/sh\nIFS= read -r data <&3\nprintf 'xvfb-ok\\000' >&4\n",
    )
    .unwrap();
    fs::write(&xvfb, b"#!/bin/sh\n[ \"$1\" = -a ] && shift\nexec \"$@\"\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&fake_chrome, fs::Permissions::from_mode(0o700)).unwrap();
    fs::set_permissions(&xvfb, fs::Permissions::from_mode(0o700)).unwrap();
    let mut process = spawn_chrome_resolved(
        &ChromeConfig {
            binary: Some(fake_chrome.clone()),
            profile_dir: d.join("isolated"),
            mode: ChromeMode::Xvfb,
            initial_url: None,
        },
        &fake_chrome,
        &xvfb,
    )
    .unwrap();
    process
        .cdp_writer
        .as_mut()
        .unwrap()
        .write_all(b"ping\n")
        .unwrap();
    let mut reply = [0; 8];
    process
        .cdp_reader
        .as_mut()
        .unwrap()
        .read_exact(&mut reply)
        .unwrap();
    assert_eq!(&reply, b"xvfb-ok\0");
    process.shutdown();
    fs::remove_dir_all(d).unwrap();
}

#[cfg(unix)]
#[test]
fn failed_child_spawn_closes_the_session_and_drop_is_idempotent() {
    let d = temp();
    let error = match spawn_chrome(&ChromeConfig {
        binary: Some(d.join("missing-chrome")),
        profile_dir: d.join("profile"),
        mode: ChromeMode::Headless,
        initial_url: None,
    }) {
        Ok(_) => panic!("a missing executable must fail to spawn"),
        Err(error) => error,
    };
    assert!(matches!(error, ChromeError::Io(_)));
    assert!(error.to_string().contains("Io"));

    let script = d.join("immediate-exit");
    fs::write(&script, b"#!/bin/sh\nexit 0\n").unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let mut process = spawn_chrome(&ChromeConfig {
        binary: Some(script),
        profile_dir: d.join("other-profile"),
        mode: ChromeMode::Login,
        initial_url: None,
    })
    .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(10));
    process.shutdown();
    process.shutdown();
    fs::remove_dir_all(d).unwrap();
}

#[cfg(unix)]
#[test]
fn xvfb_login_builds_the_temporary_bridge_without_connecting_to_external_services() {
    let d = temp();
    let fake_chrome = d.join("fake-login-chrome");
    let xvfb = d.join("fake-login-xvfb");
    fs::write(
        &fake_chrome,
        b"#!/bin/sh\nIFS= read -r data <&3\nprintf 'login-ok\\000' >&4\n",
    )
    .unwrap();
    // The wrapper discards the bridge command and launches only the local fixture binary.
    fs::write(
        &xvfb,
        b"#!/bin/sh\n[ \"$1\" = -a ] && shift\nshift 4\nexec \"$@\"\n",
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&fake_chrome, fs::Permissions::from_mode(0o700)).unwrap();
    fs::set_permissions(&xvfb, fs::Permissions::from_mode(0o700)).unwrap();
    let mut process = spawn_chrome_resolved(
        &ChromeConfig {
            binary: Some(fake_chrome.clone()),
            profile_dir: d.join("login-profile"),
            mode: ChromeMode::Xvfb,
            initial_url: Some("https://x.com/i/flow/login".into()),
        },
        &fake_chrome,
        &xvfb,
    )
    .unwrap();
    use std::io::{Read, Write};
    process
        .cdp_writer
        .as_mut()
        .unwrap()
        .write_all(b"login\n")
        .unwrap();
    let mut reply = [0; 9];
    process
        .cdp_reader
        .as_mut()
        .unwrap()
        .read_exact(&mut reply)
        .unwrap();
    assert_eq!(&reply, b"login-ok\0");
    process.shutdown();
    fs::remove_dir_all(d).unwrap();
}

#[cfg(unix)]
#[test]
fn shutdown_terminates_a_still_running_fixture_child_and_its_group() {
    use std::os::unix::fs::PermissionsExt;
    let d = temp();
    let script = d.join("long-running-fixture");
    fs::write(&script, b"#!/bin/sh\nsleep 5\n").unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let mut process = spawn_chrome(&ChromeConfig {
        binary: Some(script),
        profile_dir: d.join("profile"),
        mode: ChromeMode::Headless,
        initial_url: None,
    })
    .unwrap();
    process.shutdown();
    assert!(process.child.is_none());
    fs::remove_dir_all(d).unwrap();
}
