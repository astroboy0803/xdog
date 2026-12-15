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
impl FetchBackend for Fake {
    fn fetch(
        &mut self,
        _: &str,
        _: FetchOptions,
        _: &Path,
        _: Option<&Path>,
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
