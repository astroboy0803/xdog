use crate::{
    cdp::{CdpClient, PipeTransport},
    chrome::{self, ChromeConfig, ChromeMode},
    tools::{
        atomic_file::write_atomic_0600,
        file_lock::{FileLock, LockError},
    },
    x::{self, Completeness, FetchOptions, XDocument, XError},
};
use clap::{Parser, Subcommand, ValueEnum};
use serde::Serialize;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

#[derive(Parser, Debug)]
#[command(name = "xdog", version, about = "Read-only X.com content capture")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}
#[derive(Subcommand, Debug)]
pub enum Command {
    Login {
        #[arg(long)]
        data_dir: Option<PathBuf>,
        #[arg(long)]
        chrome_bin: Option<PathBuf>,
        #[arg(long)]
        xvfb: bool,
    },
    Fetch {
        url: String,
        #[arg(long, value_enum, default_value = "md")]
        format: OutputFormat,
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long, default_value_t = 50)]
        max_scrolls: u32,
        #[arg(long)]
        data_dir: Option<PathBuf>,
        #[arg(long)]
        chrome_bin: Option<PathBuf>,
        #[arg(long)]
        xvfb: bool,
        #[arg(long)]
        headed: bool,
    },
    Status {
        #[arg(long, value_enum, default_value = "text")]
        format: StatusFormat,
        #[arg(long)]
        data_dir: Option<PathBuf>,
        #[arg(long)]
        chrome_bin: Option<PathBuf>,
    },
}
#[derive(Clone, Copy, Debug, ValueEnum, PartialEq, Eq)]
pub enum OutputFormat {
    Md,
    Json,
}
#[derive(Clone, Copy, Debug, ValueEnum, PartialEq, Eq)]
pub enum StatusFormat {
    Text,
    Json,
}
#[derive(Debug, PartialEq, Eq)]
pub struct RunOutput {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}
pub trait FetchBackend {
    fn fetch(
        &mut self,
        url: &str,
        options: FetchOptions,
        data_dir: &Path,
        chrome_bin: Option<&Path>,
        xvfb: bool,
        headed: bool,
    ) -> Result<XDocument, XError>;
    fn login(
        &mut self,
        data_dir: &Path,
        chrome_bin: Option<&Path>,
        xvfb: bool,
    ) -> Result<(), String>;
}

pub fn data_dir(explicit: Option<PathBuf>) -> PathBuf {
    data_dir_from(explicit, env::var_os("XDOG_DATA_DIR"), env::var_os("HOME"))
}
fn data_dir_from(
    explicit: Option<PathBuf>,
    configured: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> PathBuf {
    explicit
        .or_else(|| configured.map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from(home.unwrap_or_default()).join(".local/share/xdog"))
}
fn platform_name(is_macos: bool) -> &'static str {
    if is_macos {
        "macos"
    } else {
        "linux"
    }
}
pub fn exit_code(error: &XError) -> i32 {
    match error {
        XError::InvalidUrl | XError::InvalidOption => 2,
        XError::AuthRequired => 12,
        XError::ChallengeDetected => 13,
        XError::RateLimited => 14,
        XError::Failed => 11,
        _ => 1,
    }
}
fn map_lock(e: LockError) -> i32 {
    if matches!(e, LockError::Busy) {
        15
    } else {
        1
    }
}
fn error_diagnostic(error: &XError) -> String {
    match error {
        XError::InvalidUrl => "INVALID_URL".into(),
        XError::InvalidOption => "INVALID_OPTION".into(),
        XError::AuthRequired => "AUTH_REQUIRED".into(),
        XError::ChallengeDetected => "CHALLENGE_DETECTED".into(),
        XError::RateLimited => "RATE_LIMITED".into(),
        XError::Failed => "FETCH_FAILED".into(),
        XError::Cdp(message) => format!("EXECUTION_ERROR: {}", x::redact(message)),
    }
}

pub fn run<I: IntoIterator<Item = String>>(args: I, backend: &mut dyn FetchBackend) -> RunOutput {
    run_args(args.into_iter().collect(), backend)
}

fn run_args(args: Vec<String>, backend: &mut dyn FetchBackend) -> RunOutput {
    let cli = match Cli::try_parse_from(args) {
        Ok(c) => c,
        Err(e) => {
            let code = if e.kind() == clap::error::ErrorKind::DisplayHelp
                || e.kind() == clap::error::ErrorKind::DisplayVersion
            {
                0
            } else {
                2
            };
            let output = e.to_string();
            return RunOutput {
                code,
                stdout: if code == 0 {
                    output.clone()
                } else {
                    String::new()
                },
                stderr: if code == 0 { String::new() } else { output },
            };
        }
    };
    match cli.command {
        Command::Fetch {
            url,
            format,
            out,
            max_scrolls,
            data_dir: dir,
            chrome_bin,
            xvfb,
            headed,
        } => {
            if x::normalize_url(&url).is_err() {
                return RunOutput {
                    code: 2,
                    stdout: String::new(),
                    stderr: "InvalidUrl".into(),
                };
            }
            if max_scrolls > 100 {
                return RunOutput {
                    code: 2,
                    stdout: String::new(),
                    stderr: "InvalidOption".into(),
                };
            }
            let dir = data_dir(dir);
            let lock_path = dir.join("lock");
            let _lock = match FileLock::try_acquire(&lock_path) {
                Ok(l) => l,
                Err(e) => {
                    let code = map_lock(e);
                    return RunOutput {
                        code,
                        stdout: String::new(),
                        stderr: if code == 15 {
                            "LOCK_BUSY"
                        } else {
                            "LOCK_ERROR"
                        }
                        .into(),
                    };
                }
            };
            let doc = match backend.fetch(
                &url,
                FetchOptions {
                    max_scrolls,
                    ..FetchOptions::default()
                },
                &dir,
                chrome_bin.as_deref(),
                xvfb,
                headed,
            ) {
                Ok(d) => d,
                Err(e) => {
                    return RunOutput {
                        code: exit_code(&e),
                        stdout: String::new(),
                        stderr: error_diagnostic(&e),
                    }
                }
            };
            if doc.completeness == Completeness::Failed {
                return RunOutput {
                    code: 11,
                    stdout: String::new(),
                    stderr: "FETCH_FAILED".into(),
                };
            }
            let rendered = match format {
                OutputFormat::Md => render_markdown(&doc),
                OutputFormat::Json => serde_json::to_string_pretty(&doc).unwrap_or_default(),
            };
            if let Some(path) = out {
                if let Err(e) = write_atomic_0600(&path, rendered.as_bytes()) {
                    return RunOutput {
                        code: 1,
                        stdout: String::new(),
                        stderr: e.to_string(),
                    };
                }
                RunOutput {
                    code: 0,
                    stdout: format!("Saved {}", path.display()),
                    stderr: String::new(),
                }
            } else {
                RunOutput {
                    code: 0,
                    stdout: rendered,
                    stderr: String::new(),
                }
            }
        }
        Command::Login {
            data_dir: dir,
            chrome_bin,
            xvfb,
        } => {
            let dir = data_dir(dir);
            let _lock = match FileLock::try_acquire(&dir.join("lock")) {
                Ok(l) => l,
                Err(e) => {
                    let code = map_lock(e);
                    return RunOutput {
                        code,
                        stdout: String::new(),
                        stderr: if code == 15 {
                            "LOCK_BUSY"
                        } else {
                            "LOCK_ERROR"
                        }
                        .into(),
                    };
                }
            };
            match backend.login(&dir, chrome_bin.as_deref(), xvfb) {
                Ok(()) => RunOutput {
                    code: 0,
                    stdout: String::new(),
                    stderr: String::new(),
                },
                Err(e) => RunOutput {
                    code: 1,
                    stdout: String::new(),
                    stderr: e,
                },
            }
        }
        Command::Status {
            format,
            data_dir: dir,
            chrome_bin,
        } => {
            let dir = data_dir(dir);
            let profile = dir.join("profile");
            let exists = profile.is_dir();
            let permissions = fs::metadata(&profile).ok().map(|m| mode(&m));
            let safe = permissions == Some(0o700);
            let binary = chrome::resolve_chrome_binary(
                chrome_bin.as_deref(),
                env::var("XDOG_CHROME_BIN").ok().as_deref(),
                platform_name(cfg!(target_os = "macos")),
            )
            .ok();
            #[derive(Serialize)]
            struct Status {
                chrome: Option<String>,
                chrome_available: bool,
                profile: String,
                profile_exists: bool,
                profile_mode: Option<String>,
                profile_safe: bool,
                warning: Option<&'static str>,
            }
            let status = Status {
                chrome: binary.as_ref().map(|p| p.display().to_string()),
                chrome_available: binary.is_some(),
                profile: profile.display().to_string(),
                profile_exists: exists,
                profile_mode: permissions.map(|mode| format!("{mode:04o}")),
                profile_safe: safe,
                warning: if exists && !safe {
                    Some("profile_permissions_not_0700")
                } else {
                    None
                },
            };
            let stdout = if format == StatusFormat::Json {
                serde_json::to_string_pretty(&status).unwrap_or_default()
            } else {
                format!("Chrome: {}\nProfile: {} ({})\nUse a separate account on headless systems; do not share an authenticated profile across machines.\n",status.chrome.as_deref().unwrap_or("not found"),status.profile,if safe{"0700"}else{"missing or permissions unsafe"})
            };
            RunOutput {
                code: 0,
                stdout,
                stderr: String::new(),
            }
        }
    }
}
#[cfg(unix)]
fn mode(m: &fs::Metadata) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    m.permissions().mode() & 0o777
}
#[cfg(not(unix))]
fn mode(_: &fs::Metadata) -> u32 {
    0
}

pub fn render_markdown(d: &XDocument) -> String {
    let mut s = format!(
        "# {}\n\nSource: {}\n\nCaptured at: {}\n\n{}\n\nCompleteness: {:?}\n\nAspect status: text={:?}, note_tweet={:?}, article={:?}, quote={:?}, thread={:?}, media={:?}, links={:?}\n",
        d.title, d.source_url, d.captured_at, d.text, d.completeness,
        d.aspect_status.text,d.aspect_status.note_tweet,d.aspect_status.article,d.aspect_status.quote,d.aspect_status.thread,d.aspect_status.media,d.aspect_status.links
    );
    if let Some(q) = &d.quote {
        if q.state == x::AspectState::Unavailable {
            if let Some(u) = &q.url {
                s.push_str(&format!("\nUnavailable quoted content: {u}\n"));
            }
        } else if let Some(t) = &q.text {
            s.push_str("\n## Quoted post\n\n");
            if let Some(url) = &q.url {
                s.push_str(&format!("Quoted source: {url}\n\n"));
            }
            s.push_str(&format!("{t}\n"));
        }
    }
    if !d.article_blocks.is_empty() {
        s.push_str("\n## Article\n");
        for b in &d.article_blocks {
            match b.kind.as_str() {
                "h1" => s.push_str(&format!("\n# {}\n", b.text)),
                "h2" => s.push_str(&format!("\n## {}\n", b.text)),
                "h3" => s.push_str(&format!("\n### {}\n", b.text)),
                "li" => s.push_str(&format!("\n- {}\n", b.text)),
                "pre" | "code" | "table" => {
                    s.push_str(&format!("\n```text\n{}\n```\n", b.text));
                }
                _ => s.push_str(&format!("\n{}\n", b.text)),
            }
            if let Some(url) = &b.url {
                s.push_str(&format!("\nEmbedded URL: {url}\n"));
            }
        }
    }
    if !d.thread.is_empty() {
        s.push_str("\n## Thread\n");
        for item in &d.thread {
            s.push_str(&format!("\n{}\n", item.text));
        }
    }
    for m in d.media.iter().chain(d.unmatched_media.iter()) {
        if !m.url.starts_with("blob:") {
            s.push_str(&format!(
                "\n![{}]({})\n",
                m.alt_text.as_deref().unwrap_or("media"),
                m.url
            ));
        }
    }
    for l in &d.links {
        s.push_str(&format!("\nLink: {}\n", l.url));
    }
    for r in &d.missing_reasons {
        s.push_str(&format!("\nMissing: {r}\n"));
    }
    s
}

pub struct SystemBackend;
static LOGIN_INTERRUPTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn fetch_chrome_mode(xvfb: bool, headed: bool) -> ChromeMode {
    if xvfb {
        ChromeMode::Xvfb
    } else if headed {
        ChromeMode::Headed
    } else {
        ChromeMode::Headless
    }
}
#[cfg(unix)]
extern "C" fn login_interrupt(_: libc::c_int) {
    LOGIN_INTERRUPTED.store(true, std::sync::atomic::Ordering::SeqCst);
}
impl FetchBackend for SystemBackend {
    fn fetch(
        &mut self,
        url: &str,
        options: FetchOptions,
        data: &Path,
        bin: Option<&Path>,
        xvfb: bool,
        headed: bool,
    ) -> Result<XDocument, XError> {
        let profile = data.join("profile");
        let config = ChromeConfig {
            binary: bin.map(Path::to_path_buf),
            profile_dir: profile,
            mode: fetch_chrome_mode(xvfb, headed),
            initial_url: None,
        };
        let mut process = chrome::spawn_chrome(&config).map_err(|e| XError::Cdp(e.to_string()))?;
        let reader = process
            .cdp_reader
            .take()
            .ok_or_else(|| XError::Cdp("pipe missing".into()))?;
        let writer = process
            .cdp_writer
            .take()
            .ok_or_else(|| XError::Cdp("pipe missing".into()))?;
        use std::os::fd::AsRawFd;
        let fd = reader.as_raw_fd();
        let transport = PipeTransport::new(writer, reader).with_poll_fd(fd);
        let mut client = CdpClient::new(transport);
        let result = client
            .attach_to_page(std::time::Duration::from_secs(options.timeout_secs.max(1)))
            .map_err(|error| XError::Cdp(x::redact(&error.to_string())))
            .and_then(|_| x::fetch_url(&mut client, url, options));
        drop(client);
        process.shutdown();
        result
    }
    fn login(&mut self, data: &Path, bin: Option<&Path>, xvfb: bool) -> Result<(), String> {
        if xvfb && cfg!(target_os = "linux") {
            println!("登入視窗使用本機 VNC。請建立 SSH 隧道：ssh -L 6080:127.0.0.1:6080 <server>，再開啟 http://127.0.0.1:6080/vnc.html。\n");
        }
        let config = ChromeConfig {
            binary: bin.map(Path::to_path_buf),
            profile_dir: data.join("profile"),
            mode: if xvfb {
                ChromeMode::Xvfb
            } else {
                ChromeMode::Login
            },
            initial_url: Some("https://x.com/i/flow/login".into()),
        };
        let mut process = chrome::spawn_chrome(&config).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::sync::atomic::Ordering;
            LOGIN_INTERRUPTED.store(false, Ordering::SeqCst);
            // SAFETY: handler sets an atomic flag; the previous handler is restored before returning.
            let previous = unsafe {
                libc::signal(
                    libc::SIGINT,
                    login_interrupt as *const () as libc::sighandler_t,
                )
            };
            loop {
                if LOGIN_INTERRUPTED.load(Ordering::SeqCst) {
                    process.shutdown();
                    unsafe {
                        libc::signal(libc::SIGINT, previous);
                    }
                    return Ok(());
                }
                if let Some(status) = process
                    .child
                    .as_mut()
                    .and_then(|child| child.try_wait().ok().flatten())
                {
                    process.shutdown();
                    unsafe {
                        libc::signal(libc::SIGINT, previous);
                    }
                    return if status.success() {
                        Ok(())
                    } else {
                        Err("Chrome login process failed".into())
                    };
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
        #[cfg(not(unix))]
        {
            let _ = process.child.as_mut().and_then(|child| child.wait().ok());
            process.shutdown();
            Ok(())
        }
    }
}

#[cfg(test)]
mod test;
