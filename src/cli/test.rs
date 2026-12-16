use super::*;
use crate::x::{
    ArticleBlock, AspectState, AspectStatus, LinkItem, MediaItem, QuoteItem, ThreadItem,
};
use std::{
    cell::Cell,
    fs,
    time::{SystemTime, UNIX_EPOCH},
};
static NEXT_TEMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static LOGIN_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn temp() -> PathBuf {
    let p = env::temp_dir().join(format!(
        "xdog-cli-{}-{}-{}",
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
fn doc(state: Completeness) -> XDocument {
    XDocument {
        source_url: "https://x.com/a/status/1".into(),
        canonical_url: "https://x.com/i/web/status/1".into(),
        title: "A title".into(),
        captured_at: "now".into(),
        author: "A".into(),
        text: "Complete body".into(),
        links: vec![LinkItem {
            url: "https://example.org".into(),
            display_url: None,
        }],
        media: vec![MediaItem {
            id: None,
            kind: "image".into(),
            url: "https://pbs.twimg.com/a.jpg".into(),
            alt_text: Some("alt".into()),
            unmatched: false,
        }],
        unmatched_media: vec![],
        quote: Some(QuoteItem {
            url: Some("https://x.com/i/web/status/2".into()),
            text: None,
            state: AspectState::Unavailable,
        }),
        thread: vec![ThreadItem {
            id: "1".into(),
            author_id: "u".into(),
            conversation_id: "1".into(),
            text: "body".into(),
        }],
        article_blocks: vec![ArticleBlock {
            kind: "text".into(),
            text: "body".into(),
            media_id: None,
            url: None,
        }],
        completeness: state,
        aspect_status: AspectStatus {
            text: AspectState::Complete,
            note_tweet: AspectState::NotApplicable,
            article: AspectState::NotApplicable,
            quote: AspectState::Unavailable,
            thread: AspectState::Complete,
            media: AspectState::Complete,
            links: AspectState::Complete,
        },
        missing_reasons: vec!["quoted_content_unavailable".into()],
    }
}
struct Fake {
    calls: Cell<u32>,
    result: Result<XDocument, XError>,
}
struct ModeRecorder {
    seen: Cell<(bool, bool)>,
}
impl FetchBackend for ModeRecorder {
    fn fetch(
        &mut self,
        _: &str,
        _: FetchOptions,
        _: &Path,
        _: Option<&Path>,
        xvfb: bool,
        headed: bool,
    ) -> Result<XDocument, XError> {
        self.seen.set((xvfb, headed));
        Ok(doc(Completeness::Full))
    }
    fn login(&mut self, _: &Path, _: Option<&Path>, _: bool) -> Result<(), String> {
        Ok(())
    }
}
struct LoginFailure;
impl FetchBackend for LoginFailure {
    fn fetch(
        &mut self,
        _: &str,
        _: FetchOptions,
        _: &Path,
        _: Option<&Path>,
        _: bool,
        _: bool,
    ) -> Result<XDocument, XError> {
        Err(XError::Failed)
    }
    fn login(&mut self, _: &Path, _: Option<&Path>, _: bool) -> Result<(), String> {
        Err("fixture login failure".into())
    }
}
impl FetchBackend for Fake {
    fn fetch(
        &mut self,
        _: &str,
        _: FetchOptions,
        _: &Path,
        _: Option<&Path>,
        _: bool,
        _: bool,
    ) -> Result<XDocument, XError> {
        self.calls.set(self.calls.get() + 1);
        self.result.clone()
    }
    fn login(&mut self, _: &Path, _: Option<&Path>, _: bool) -> Result<(), String> {
        Ok(())
    }
}
fn args(dir: &Path, tail: &[&str]) -> Vec<String> {
    let mut a = vec![
        "xdog".into(),
        "fetch".into(),
        "https://x.com/a/status/123".into(),
        "--data-dir".into(),
        dir.to_string_lossy().into(),
    ];
    a.extend(tail.iter().map(|s| s.to_string()));
    a
}

#[test]
fn fetch_rejects_invalid_url_without_backend() {
    let d = temp();
    let mut b = Fake {
        calls: Cell::new(0),
        result: Ok(doc(Completeness::Full)),
    };
    let o = run(
        [
            "xdog".into(),
            "fetch".into(),
            "https://example.com/status/1".into(),
        ],
        &mut b,
    );
    assert_eq!(o.code, 2);
    assert_eq!(b.calls.get(), 0);
    assert!(!d.join("lock").exists());
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn fetch_passes_headed_flag_and_xvfb_takes_precedence() {
    let d = temp();
    let mut backend = ModeRecorder {
        seen: Cell::new((false, false)),
    };
    let headed = run(args(&d, &["--headed"]), &mut backend);
    assert_eq!(headed.code, 0);
    assert_eq!(backend.seen.get(), (false, true));

    let xvfb_and_headed = run(args(&d, &["--xvfb", "--headed"]), &mut backend);
    assert_eq!(xvfb_and_headed.code, 0);
    assert_eq!(backend.seen.get(), (true, true));
    assert_eq!(fetch_chrome_mode(false, true), ChromeMode::Headed);
    assert_eq!(fetch_chrome_mode(true, true), ChromeMode::Xvfb);
    fs::remove_dir_all(d).unwrap();
}
#[test]
fn fetch_outputs_md_json_and_atomic_file() {
    let d = temp();
    let mut b = Fake {
        calls: Cell::new(0),
        result: Ok(doc(Completeness::Full)),
    };
    let md = run(args(&d, &["--format", "md"]), &mut b);
    assert_eq!(md.code, 0);
    for s in [
        "Source:",
        "A title",
        "Complete body",
        "pbs.twimg.com",
        "https://x.com/i/web/status/2",
    ] {
        assert!(md.stdout.contains(s), "{s}");
    }
    let js = run(args(&d, &["--format", "json"]), &mut b);
    assert!(js.stdout.contains("completeness"));
    let out = d.join("post.md");
    let saved = run(args(&d, &["--out", out.to_str().unwrap()]), &mut b);
    assert_eq!(saved.code, 0);
    assert_eq!(fs::read_to_string(&out).unwrap(), md.stdout);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&out).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    fs::remove_dir_all(d).unwrap();
}
#[test]
fn exit_codes_for_partial_failed_and_safety_errors() {
    for (state, code) in [
        (Ok(doc(Completeness::Partial)), 0),
        (Err(XError::Failed), 11),
        (Err(XError::AuthRequired), 12),
        (Err(XError::ChallengeDetected), 13),
        (Err(XError::RateLimited), 14),
    ] {
        let d = temp();
        let mut b = Fake {
            calls: Cell::new(0),
            result: state,
        };
        let o = run(args(&d, &[]), &mut b);
        assert_eq!(o.code, code);
        if code == 0 {
            assert!(o.stdout.contains("https://x.com/i/web/status/2"));
        }
        fs::remove_dir_all(d).unwrap();
    }
}
#[test]
fn lock_busy_returns_immediately_without_queue() {
    let d = temp();
    let held = FileLock::try_acquire(&d.join("lock")).unwrap();
    let mut b = Fake {
        calls: Cell::new(0),
        result: Ok(doc(Completeness::Full)),
    };
    let o = run(args(&d, &[]), &mut b);
    assert_eq!(o.code, 15);
    assert_eq!(o.stderr, "LOCK_BUSY");
    assert_eq!(b.calls.get(), 0);
    drop(held);
    fs::remove_dir_all(d).unwrap();
}
#[test]
fn status_offline_reports_profile_permission_warning() {
    let d = temp();
    let p = d.join("profile");
    fs::create_dir_all(&p).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut b = Fake {
        calls: Cell::new(0),
        result: Err(XError::Failed),
    };
    let out = run(
        [
            "xdog".into(),
            "status".into(),
            "--format".into(),
            "json".into(),
            "--data-dir".into(),
            d.to_string_lossy().into(),
        ],
        &mut b,
    );
    assert_eq!(out.code, 0);
    assert!(out.stdout.contains("profile_permissions_not_0700"));
    assert_eq!(b.calls.get(), 0);
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn fetch_validates_scroll_limit_failed_document_and_unwritable_output() {
    let d = temp();
    let mut b = Fake {
        calls: Cell::new(0),
        result: Ok(doc(Completeness::Full)),
    };
    let too_many = run(args(&d, &["--max-scrolls", "101"]), &mut b);
    assert_eq!(too_many.code, 2);
    assert_eq!(too_many.stderr, "InvalidOption");
    assert_eq!(b.calls.get(), 0);

    b.result = Ok(doc(Completeness::Failed));
    let failed = run(args(&d, &[]), &mut b);
    assert_eq!(failed.code, 11);
    assert_eq!(failed.stderr, "FETCH_FAILED");

    b.result = Ok(doc(Completeness::Full));
    let directory = d.join("directory");
    fs::create_dir(&directory).unwrap();
    let write_error = run(args(&d, &["--out", directory.to_str().unwrap()]), &mut b);
    assert_eq!(write_error.code, 1);
    assert!(!write_error.stderr.is_empty());
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn login_help_status_text_and_backend_errors_have_stable_outputs() {
    let d = temp();
    let mut b = Fake {
        calls: Cell::new(0),
        result: Err(XError::Failed),
    };
    let help = run(["xdog".into(), "--help".into()], &mut b);
    assert_eq!(help.code, 0);
    assert!(help.stdout.contains("Usage:"));
    let invalid = run(["xdog".into(), "unknown".into()], &mut b);
    assert_eq!(invalid.code, 2);
    assert!(!invalid.stderr.is_empty());

    let login = run(
        [
            "xdog".into(),
            "login".into(),
            "--data-dir".into(),
            d.to_string_lossy().into(),
        ],
        &mut b,
    );
    assert_eq!(login.code, 0);
    let status = run(
        [
            "xdog".into(),
            "status".into(),
            "--data-dir".into(),
            d.to_string_lossy().into(),
        ],
        &mut b,
    );
    assert_eq!(status.code, 0);
    assert!(status.stdout.contains("Chrome:"));
    let version = run(["xdog".into(), "--version".into()], &mut b);
    assert_eq!(version.code, 0);
    assert!(version.stdout.contains("xdog"));
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn markdown_renders_each_article_kind_and_omits_blob_urls() {
    let mut d = doc(Completeness::Partial);
    d.quote = Some(QuoteItem {
        url: Some("https://x.com/quoted_author/status/2".into()),
        text: Some("quoted text".into()),
        state: AspectState::Complete,
    });
    d.article_blocks = [
        "h1", "h2", "h3", "li", "pre", "code", "table", "image", "unknown",
    ]
    .into_iter()
    .map(|kind| ArticleBlock {
        kind: kind.into(),
        text: format!("content-{kind}"),
        media_id: None,
        url: Some("https://example.org/inside".into()),
    })
    .collect();
    d.media.push(MediaItem {
        id: None,
        kind: "video".into(),
        url: "blob:private".into(),
        alt_text: None,
        unmatched: false,
    });
    d.unmatched_media.push(MediaItem {
        id: None,
        kind: "image".into(),
        url: "https://pbs.twimg.com/unmatched.jpg".into(),
        alt_text: None,
        unmatched: true,
    });
    let markdown = render_markdown(&d);
    for expected in [
        "## Quoted post",
        "Quoted source: https://x.com/quoted_author/status/2",
        "# content-h1",
        "## content-h2",
        "### content-h3",
        "- content-li",
        "```text",
        "Embedded URL:",
        "content-unknown",
        "unmatched.jpg",
    ] {
        assert!(markdown.contains(expected), "missing {expected}");
    }
    assert!(!markdown.contains("blob:"));
}

#[cfg(unix)]
#[test]
fn system_backend_uses_only_a_fake_chrome_process() {
    let _guard = LOGIN_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    use std::os::unix::fs::PermissionsExt;
    let d = temp();
    let success = d.join("fake-success");
    fs::write(&success, b"#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&success, fs::Permissions::from_mode(0o700)).unwrap();
    let mut backend = SystemBackend;
    assert!(backend
        .login(&d.join("login"), Some(&success), false)
        .is_ok());

    let failure = d.join("fake-failure");
    fs::write(&failure, b"#!/bin/sh\nexit 7\n").unwrap();
    fs::set_permissions(&failure, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(
        backend
            .login(&d.join("failed-login"), Some(&failure), false)
            .unwrap_err(),
        "Chrome login process failed"
    );

    let waiting = d.join("fake-waiting");
    fs::write(&waiting, b"#!/bin/sh\nsleep 1\n").unwrap();
    fs::set_permissions(&waiting, fs::Permissions::from_mode(0o700)).unwrap();
    let fetch_result = backend.fetch(
        "https://x.com/a/status/1",
        FetchOptions::default(),
        &d.join("fetch"),
        Some(&waiting),
        false,
        true,
    );
    assert!(matches!(fetch_result, Err(XError::Cdp(_))));
    fs::remove_dir_all(d).unwrap();
}

#[cfg(unix)]
#[test]
fn system_backend_fetches_through_a_fake_fd_pipe_cdp_session() {
    use std::os::unix::fs::PermissionsExt;
    let d = temp();
    let script = d.join("fake-cdp-chrome");
    let fixture = r#"{"fixture":{"tweet":{"rest_id":"1","legacy":{"full_text":"system backend fixture","entities":{"urls":[]},"extended_entities":{"media":[]}}}},"title":"Offline Chrome Fixture","text":"system backend fixture","thread":[],"thread_has_more":false}"#;
    let escaped = fixture.replace('\\', "\\\\").replace('"', "\\\"");
    let content = r#"#!/bin/bash
while IFS= read -r -d '' frame <&3; do
 id=$(printf '%s' "$frame" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
 case "$frame" in
  *Target.getTargets*) result='{"targetInfos":[{"targetId":"page","type":"page"}]}' ;;
  *Target.attachToTarget*) result='{"sessionId":"session"}' ;;
  *Page.navigate*)
   printf '%s\0' '{"method":"Network.requestWillBeSent","params":{"requestId":"request","loaderId":"loader","request":{"url":"https://x.com/i/api/graphql/hash/TweetDetail?variables=%7B%7D"}}}' '{"method":"Network.responseReceived","params":{"requestId":"request","loaderId":"loader","response":{"status":200}}}' '{"method":"Network.loadingFinished","params":{"requestId":"request","loaderId":"loader"}}' >&4
   result='{"loaderId":"loader"}' ;;
  *Network.getResponseBody*) result='{"body":"{}"}' ;;
  *Runtime.evaluate*) result='{"result":{"value":"__FIXTURE__"}}' ;;
  *) result='{}' ;;
 esac
 printf '{"id":%s,"result":%s}\0' "$id" "$result" >&4
done
"#
    .replace("__FIXTURE__", &escaped);
    fs::write(&script, content).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    let mut backend = SystemBackend;
    let result = backend
        .fetch(
            "https://x.com/a/status/1",
            FetchOptions {
                max_scrolls: 0,
                timeout_secs: 2,
                quiet_ms: 1,
            },
            &d,
            Some(&script),
            false,
            false,
        )
        .unwrap();
    assert_eq!(result.text, "system backend fixture");
    assert_eq!(result.title, "Offline Chrome Fixture");
    assert_eq!(result.source_url, "https://x.com/a/status/1");
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn semantic_error_mappings_cover_each_public_error_category() {
    for (error, expected_code, expected_message) in [
        (XError::InvalidUrl, 2, "INVALID_URL"),
        (XError::InvalidOption, 2, "INVALID_OPTION"),
        (XError::AuthRequired, 12, "AUTH_REQUIRED"),
        (XError::ChallengeDetected, 13, "CHALLENGE_DETECTED"),
        (XError::RateLimited, 14, "RATE_LIMITED"),
        (XError::Failed, 11, "FETCH_FAILED"),
        (
            XError::Cdp("transport auth_token=private-detail".into()),
            1,
            "EXECUTION_ERROR: transport [redacted]",
        ),
    ] {
        assert_eq!(exit_code(&error), expected_code);
        assert_eq!(error_diagnostic(&error), expected_message);
    }
    assert_eq!(map_lock(LockError::Busy), 15);
    assert_eq!(map_lock(LockError::Io(std::io::Error::other("disk"))), 1);
}

#[test]
fn status_reports_safe_profile_and_fetch_errors_keep_semantic_codes() {
    let d = temp();
    let profile = d.join("profile");
    fs::create_dir_all(&profile).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&profile, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let mut b = Fake {
        calls: Cell::new(0),
        result: Err(XError::InvalidOption),
    };
    let status = run(
        [
            "xdog".into(),
            "status".into(),
            "--format".into(),
            "json".into(),
            "--data-dir".into(),
            d.to_string_lossy().into(),
        ],
        &mut b,
    );
    assert_eq!(status.code, 0);
    assert!(status.stdout.contains("\"profile_safe\": true"));
    let error = run(args(&d, &[]), &mut b);
    assert_eq!(error.code, 2);
    assert_eq!(error.stderr, "INVALID_OPTION");
    b.result = Err(XError::Cdp("Remote error: safe diagnostic".into()));
    let cdp_error = run(args(&d, &[]), &mut b);
    assert_eq!(cdp_error.code, 1);
    assert_eq!(
        cdp_error.stderr,
        "EXECUTION_ERROR: Remote error: safe diagnostic"
    );
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn data_directory_precedence_and_platform_names_are_deterministic() {
    assert_eq!(
        data_dir_from(
            Some(PathBuf::from("explicit")),
            Some("configured".into()),
            Some("home".into())
        ),
        PathBuf::from("explicit")
    );
    assert_eq!(
        data_dir_from(None, Some("configured".into()), Some("home".into())),
        PathBuf::from("configured")
    );
    assert_eq!(
        data_dir_from(None, None, Some("home".into())),
        PathBuf::from("home/.local/share/xdog")
    );
    assert_eq!(
        data_dir_from(None, None, None),
        PathBuf::from(".local/share/xdog")
    );
    assert_eq!(platform_name(true), "macos");
    assert_eq!(platform_name(false), "linux");
}

#[test]
fn lock_io_failures_are_reported_by_fetch_and_login_without_calling_backend() {
    let d = temp();
    let file = d.join("not-directory");
    fs::write(&file, b"blocker").unwrap();
    let mut backend = Fake {
        calls: Cell::new(0),
        result: Err(XError::Failed),
    };
    let fetch = run(args(&file, &[]), &mut backend);
    assert_eq!(fetch.code, 1);
    assert_eq!(fetch.stderr, "LOCK_ERROR");
    let login = run(
        [
            "xdog".into(),
            "login".into(),
            "--data-dir".into(),
            file.to_string_lossy().into(),
        ],
        &mut backend,
    );
    assert_eq!(login.code, 1);
    assert_eq!(login.stderr, "LOCK_ERROR");
    assert_eq!(backend.calls.get(), 0);
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn login_interrupt_handler_sets_only_the_cooperative_flag() {
    let _guard = LOGIN_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    LOGIN_INTERRUPTED.store(false, std::sync::atomic::Ordering::SeqCst);
    login_interrupt(0);
    assert!(LOGIN_INTERRUPTED.load(std::sync::atomic::Ordering::SeqCst));
    LOGIN_INTERRUPTED.store(false, std::sync::atomic::Ordering::SeqCst);
}

#[test]
fn login_reports_backend_failure_and_returns_when_cooperative_cancel_arrives() {
    let _guard = LOGIN_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let d = temp();
    let mut failure = LoginFailure;
    let failed = run(
        [
            "xdog".into(),
            "login".into(),
            "--data-dir".into(),
            d.join("fail").to_string_lossy().into(),
        ],
        &mut failure,
    );
    assert_eq!(failed.code, 1);
    assert_eq!(failed.stderr, "fixture login failure");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let script = d.join("waiting-chrome");
        fs::write(&script, b"#!/bin/sh\nsleep 3\n").unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
        LOGIN_INTERRUPTED.store(false, std::sync::atomic::Ordering::SeqCst);
        let trigger = std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(25));
            LOGIN_INTERRUPTED.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        let mut backend = SystemBackend;
        assert!(backend
            .login(&d.join("cancelled"), Some(&script), false)
            .is_ok());
        trigger.join().unwrap();
        assert!(LOGIN_INTERRUPTED.load(std::sync::atomic::Ordering::SeqCst));
        LOGIN_INTERRUPTED.store(false, std::sync::atomic::Ordering::SeqCst);
    }
    fs::remove_dir_all(d).unwrap();
}

#[test]
fn login_lock_contention_returns_without_invoking_the_backend() {
    let d = temp();
    let held = FileLock::try_acquire(&d.join("lock")).unwrap();
    let mut backend = Fake {
        calls: Cell::new(0),
        result: Err(XError::Failed),
    };
    let out = run(
        [
            "xdog".into(),
            "login".into(),
            "--data-dir".into(),
            d.to_string_lossy().into(),
        ],
        &mut backend,
    );
    assert_eq!(out.code, 15);
    assert_eq!(out.stderr, "LOCK_BUSY");
    assert_eq!(backend.calls.get(), 0);
    drop(held);
    fs::remove_dir_all(d).unwrap();
}
