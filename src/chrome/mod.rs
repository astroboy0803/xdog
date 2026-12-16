use std::os::fd::{FromRawFd, RawFd};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChromeMode {
    Headless,
    Headed,
    Xvfb,
    Login,
}
#[derive(Clone, Debug)]
pub struct ChromeConfig {
    pub binary: Option<PathBuf>,
    pub profile_dir: PathBuf,
    pub mode: ChromeMode,
    pub initial_url: Option<String>,
}
#[derive(Debug)]
pub enum ChromeError {
    BinaryNotFound(Vec<PathBuf>),
    UnsafeProfilePath(PathBuf),
    Io(io::Error),
}
impl std::fmt::Display for ChromeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for ChromeError {}

pub fn resolve_chrome_binary(
    explicit: Option<&Path>,
    env_value: Option<&str>,
    platform: &str,
) -> Result<PathBuf, ChromeError> {
    let mut tried = Vec::new();
    if let Some(p) = explicit {
        tried.push(p.to_path_buf());
        if executable(p) {
            return Ok(p.to_path_buf());
        }
    }
    if let Some(e) = env_value {
        let p = PathBuf::from(e);
        tried.push(p.clone());
        if executable(&p) {
            return Ok(p);
        }
    }
    let candidates: Vec<PathBuf> = if platform == "macos" {
        vec![PathBuf::from(
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        )]
    } else {
        vec![
            PathBuf::from("/usr/bin/google-chrome-stable"),
            PathBuf::from("/usr/bin/google-chrome"),
            PathBuf::from("/opt/google/chrome/google-chrome"),
            PathBuf::from("/usr/lib/google-chrome/google-chrome"),
        ]
    };
    for p in candidates {
        tried.push(p.clone());
        if executable(&p) {
            return Ok(p);
        }
    }
    Err(ChromeError::BinaryNotFound(tried))
}
fn platform_name(is_macos: bool) -> &'static str {
    if is_macos {
        "macos"
    } else {
        "linux"
    }
}
fn executable(p: &Path) -> bool {
    p.is_file() && {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::metadata(p).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
        }
        #[cfg(not(unix))]
        {
            true
        }
    }
}

pub fn prepare_profile_dir(path: &Path) -> Result<(), ChromeError> {
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        let mac = home.join("Library/Application Support/Google/Chrome");
        let linux = home.join(".config/google-chrome");
        let canonical = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        if path == canonical(&mac)
            || path.starts_with(canonical(&mac))
            || path == canonical(&linux)
            || path.starts_with(canonical(&linux))
        {
            return Err(ChromeError::UnsafeProfilePath(path));
        }
    }
    fs::create_dir_all(&path).map_err(ChromeError::Io)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).map_err(ChromeError::Io)?;
    }
    Ok(())
}

pub fn launch_args(config: &ChromeConfig) -> Vec<String> {
    let mut a = Vec::new();
    if config.mode != ChromeMode::Login {
        a.push("--remote-debugging-pipe".into());
    }
    a.extend([
        format!("--user-data-dir={}", config.profile_dir.display()),
        "--no-first-run".into(),
        "--no-default-browser-check".into(),
    ]);
    if config.mode != ChromeMode::Login {
        a.push("--disable-sync".into());
    }
    if config.mode == ChromeMode::Headless {
        a.push("--headless=new".into());
    }
    if let Some(url) = &config.initial_url {
        a.push(url.clone());
    }
    a
}

pub struct ChromeProcess {
    pub(crate) child: Option<Child>,
    process_group: Option<i32>,
    pub cdp_writer: Option<fs::File>,
    pub cdp_reader: Option<fs::File>,
}
impl ChromeProcess {
    pub fn shutdown(&mut self) {
        self.cdp_writer.take();
        self.cdp_reader.take();
        if self.child.is_none() && self.process_group.is_none() {
            return;
        }
        let grace = Instant::now() + Duration::from_millis(250);
        while Instant::now() < grace {
            if self
                .child
                .as_mut()
                .and_then(|c| c.try_wait().ok().flatten())
                .is_some()
            {
                self.child.take();
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        #[cfg(unix)]
        if let Some(pid) = self.process_group {
            // SAFETY: process_group is created for the managed child process.
            unsafe {
                libc::kill(-pid, libc::SIGTERM);
            }
        }
        let term_grace = Instant::now() + Duration::from_millis(250);
        while Instant::now() < term_grace {
            if self
                .child
                .as_mut()
                .and_then(|c| c.try_wait().ok().flatten())
                .is_some()
            {
                self.child.take();
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        #[cfg(unix)]
        if let Some(pid) = self.process_group {
            // SAFETY: negative pid targets the process group created for this child.
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
        }
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.process_group.take();
    }
}
impl Drop for ChromeProcess {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(unix)]
fn make_pipe() -> io::Result<[RawFd; 2]> {
    let mut fds = [-1; 2]; // SAFETY: fds is writable and has room for two descriptors.
    if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(fds)
    }
}

pub fn spawn_chrome(config: &ChromeConfig) -> Result<ChromeProcess, ChromeError> {
    prepare_profile_dir(&config.profile_dir)?;
    let binary = configured_binary(
        config.binary.as_deref(),
        env::var("XDOG_CHROME_BIN").ok().as_deref(),
        platform_name(cfg!(target_os = "macos")),
    )?;
    spawn_chrome_resolved(config, &binary, Path::new("xvfb-run"))
}

fn configured_binary(
    explicit: Option<&Path>,
    environment: Option<&str>,
    platform: &str,
) -> Result<PathBuf, ChromeError> {
    if let Some(binary) = explicit {
        return Ok(binary.to_path_buf());
    }
    resolve_chrome_binary(None, environment, platform)
}

fn spawn_chrome_resolved(
    config: &ChromeConfig,
    binary: &Path,
    xvfb_runner: &Path,
) -> Result<ChromeProcess, ChromeError> {
    let args = launch_args(config);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        if config.mode == ChromeMode::Login {
            let mut cmd = Command::new(binary);
            cmd.args(&args);
            cmd.process_group(0);
            cmd.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            let child = cmd.spawn().map_err(ChromeError::Io)?;
            let process_group = Some(child.id() as i32);
            return Ok(ChromeProcess {
                child: Some(child),
                process_group,
                cdp_writer: None,
                cdp_reader: None,
            });
        }
        let input = make_pipe().map_err(ChromeError::Io)?;
        let output = match make_pipe() {
            Ok(v) => v,
            Err(e) => {
                unsafe {
                    libc::close(input[0]);
                    libc::close(input[1]);
                }
                return Err(ChromeError::Io(e));
            }
        };
        let xvfb_login = config.mode == ChromeMode::Xvfb && config.initial_url.is_some();
        let mut cmd = if config.mode == ChromeMode::Xvfb {
            let mut c = Command::new(xvfb_runner);
            c.arg("-a");
            if xvfb_login {
                let bridge = "set -eu; command -v x11vnc >/dev/null; command -v websockify >/dev/null; test -f /usr/share/novnc/vnc.html; x11vnc -localhost -forever -display \"$DISPLAY\" -rfbport 5900 3>&- 4>&- & websockify --web /usr/share/novnc 127.0.0.1:6080 127.0.0.1:5900 3>&- 4>&- & exec \"$@\"";
                c.arg("sh")
                    .arg("-c")
                    .arg(bridge)
                    .arg("xdog-login")
                    .arg(binary)
                    .args(&args);
            } else {
                c.arg(binary).args(&args);
            }
            c
        } else {
            let mut c = Command::new(binary);
            c.args(&args);
            c
        };
        cmd.process_group(0);
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let child_input_read = input[0];
        let child_output_write = output[1];
        // SAFETY: descriptors are valid until spawn completes; child setup only duplicates/closes inherited pipe ends.
        unsafe {
            cmd.pre_exec(move || {
                if libc::dup2(child_input_read, 3) < 0 || libc::dup2(child_output_write, 4) < 0 {
                    return Err(io::Error::last_os_error());
                }
                for fd in [input[0], input[1], output[0], output[1]] {
                    if fd != 3 && fd != 4 {
                        libc::close(fd);
                    }
                }
                Ok(())
            });
        }
        let child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                unsafe {
                    for fd in [input[0], input[1], output[0], output[1]] {
                        libc::close(fd);
                    }
                }
                return Err(ChromeError::Io(e));
            }
        };
        unsafe {
            libc::close(input[0]);
            libc::close(output[1]);
        }
        // SAFETY: ownership of the remaining descriptors transfers to File.
        let writer = unsafe { fs::File::from_raw_fd(input[1]) };
        let reader = unsafe { fs::File::from_raw_fd(output[0]) };
        Ok(ChromeProcess {
            process_group: Some(child.id() as i32),
            child: Some(child),
            cdp_writer: Some(writer),
            cdp_reader: Some(reader),
        })
    }
    #[cfg(not(unix))]
    {
        let _ = (binary, args);
        Err(ChromeError::Io(io::Error::new(
            io::ErrorKind::Unsupported,
            "pipe transport requires POSIX",
        )))
    }
}

#[cfg(test)]
mod test;
