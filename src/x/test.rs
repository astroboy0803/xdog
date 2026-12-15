use super::*;
use crate::cdp::CdpError;
use std::{collections::VecDeque, time::Instant};

#[test]
fn normalize_url_whitelist_and_reject_ssrf() {
    for url in [
        "https://x.com/name/status/123?s=4",
        "https://twitter.com/name/status/123?t=x",
        "mobile.x.com/i/web/status/123",
        "https://www.x.com/i/article/321",
    ] {
        assert!(normalize_url(url).is_ok(), "{url}");
    }
    assert_eq!(
        normalize_url("https://x.com/name/status/123?s=4")
            .unwrap()
            .canonical_url,
        "https://x.com/i/web/status/123"
    );
    for url in [
        "https://evilx.com/name/status/1",
        "http://x.com/name/status/1",
        "file:///tmp/x",
        "https://x.com/name/status/127.0.0.1",
        "https://127.0.0.1/status/1",
        "https://x.com/i/article/abc",
    ] {
        assert_eq!(normalize_url(url), Err(XError::InvalidUrl), "{url}");
    }
}

fn doc_root() -> Value {
    json!({"tweet":{"rest_id":"1","legacy":{"id_str":"1","full_text":"main post","entities":{"urls":[{"expanded_url":"https://example.org/path","display_url":"example.org/path"}],"media":[]},"extended_entities":{"media":[{"id_str":"m1","type":"photo","media_url_https":"https://pbs.twimg.com/media/a.jpg","ext_alt_text":"photo"}]}}}})
}
#[test]
fn fetch_note_tweet_links_and_media_full() {
    let mut root = doc_root();
    root["tweet"]["legacy"]["full_text"] = json!("short");
    root["tweet"]["legacy"]["note_tweet"] =
        json!({"note_tweet_results":{"result":{"text":"A long note body"}}});
    root["tweet"]["legacy"]["extended_entities"]["media"].as_array_mut().unwrap().push(json!({"id_str":"v1","type":"video","video_info":{"variants":[{"content_type":"video/mp4","bitrate":400,"url":"https://video.example/low.mp4"},{"content_type":"video/mp4","bitrate":800,"url":"https://video.example/high.mp4"},{"content_type":"video/mp4","bitrate":900,"url":"blob:fake"}]}}));
    let target = normalize_url("https://x.com/a/status/1").unwrap();
    let d = parse_document(&target, &target.canonical_url, &root, &json!({}), 50).unwrap();
    assert_eq!(d.source_url, target.canonical_url);
    assert_eq!(d.text, "A long note body");
    assert_eq!(d.links[0].url, "https://example.org/path");
    assert!(d.media.iter().any(|m| m.url.ends_with("a.jpg")));
    assert!(d.media.iter().any(|m| m.url.ends_with("high.mp4")));
    assert!(d.media.iter().all(|m| !m.url.starts_with("blob:")));
    assert_eq!(d.completeness, Completeness::Full);
    root["tweet"]["legacy"]["note_tweet"]["note_tweet_results"]["result"]["text"] = Value::Null;
    root["tweet"]["legacy"]["note_tweet"]["note_tweet_results"]["result"]["is_expandable"] =
        json!(true);
    let partial = parse_document(&target, &target.canonical_url, &root, &json!({}), 50).unwrap();
    assert_eq!(partial.aspect_status.note_tweet, AspectState::Partial);
    assert!(partial
        .missing_reasons
        .contains(&"note_tweet_truncated".into()));
}

#[test]
fn fetch_quote_depth1_ledger_isolation_and_tombstone() {
    let mut root = doc_root();
    root["tweet"]["quoted_status_result"]["result"] =
        json!({"__typename":"TweetTombstone","rest_id":"77"});
    let target = normalize_url("https://x.com/a/status/1").unwrap();
    let d = parse_document(&target, &target.canonical_url, &root, &json!({}), 50).unwrap();
    let q = d.quote.unwrap();
    assert_eq!(q.state, AspectState::Unavailable);
    assert_eq!(q.url.as_deref(), Some("https://x.com/i/web/status/77"));
    assert_eq!(d.completeness, Completeness::Partial);
    let mut a = RequestLedger::default();
    let mut b = RequestLedger::default();
    a.on_event(&json!({"method":"Network.requestWillBeSent","params":{"requestId":"same","request":{"url":"https://api/a"}}}));
    b.on_event(&json!({"method":"Network.requestWillBeSent","params":{"requestId":"same","request":{"url":"https://api/b"}}}));
    assert_eq!(a.request_urls["same"], "https://api/a");
    assert_eq!(b.request_urls["same"], "https://api/b");
    let mut current = RequestLedger::for_loader(Some("new-loader".into()));
    current.on_event(&json!({"method":"Network.requestWillBeSent","params":{"requestId":"late","loaderId":"old-loader","request":{"url":"https://api/old"}}}));
    current.on_event(&json!({"method":"Network.requestWillBeSent","params":{"requestId":"new","loaderId":"new-loader","request":{"url":"https://api/new"}}}));
    assert!(!current.request_urls.contains_key("late"));
    assert!(current.request_urls.contains_key("new"));
    let mut c = CdpClient::new(QuotePipe::default());
    assert_eq!(
        fetch_quote_depth1(&mut c, "https://x.com/i/web/status/77", "77", 1)
            .unwrap()
            .as_deref(),
        Some("expanded quote body")
    );
    assert_eq!(c.transport_mut().navigations, 1);
}

#[test]
fn fetch_x_article_hybrid_id_alignment_and_degrade() {
    let target = normalize_url("https://x.com/i/article/99").unwrap();
    let mut root = doc_root();
    root["article"]["media"] = json!([{"id":"m1","kind":"image","url":"https://pbs.twimg.com/original.jpg"},{"id":"no-match","kind":"image","url":"https://pbs.twimg.com/extra.jpg"},{"id":"blob","kind":"video","url":"blob:unavailable"}]);
    let dom = json!({"article":true,"title":"Article heading","text":"body","blocks":[{"kind":"code","text":"  let x = 1;\n  run();","media_id":"m1"},{"kind":"table","text":"| A | B |","media_id":null}]});
    let d = parse_document(&target, &target.canonical_url, &root, &dom, 50).unwrap();
    assert_eq!(d.article_blocks[0].text, "  let x = 1;\n  run();");
    assert!(d.media.iter().any(|m| m.id.as_deref() == Some("m1")));
    assert_eq!(d.unmatched_media.len(), 1);
    assert!(d
        .media
        .iter()
        .chain(d.unmatched_media.iter())
        .all(|m| !m.url.starts_with("blob:")));
    assert_eq!(d.aspect_status.media, AspectState::Partial);
    assert_eq!(d.completeness, Completeness::Partial);
    let unknown = parse_document(
        &target,
        &target.canonical_url,
        &root,
        &json!({"article":false}),
        50,
    )
    .unwrap();
    assert_eq!(
        unknown.aspect_status.article,
        AspectState::UnsupportedLayout
    );
    assert_eq!(unknown.completeness, Completeness::Partial);
}

#[test]
fn fetch_bidirectional_thread_and_scroll_limit() {
    let target = normalize_url("https://x.com/a/status/1").unwrap();
    let mut root = doc_root();
    root["tweet"]["legacy"]["user"]["name"] = json!("A");
    root["thread"] = json!([{"id":"0","author":"A","author_id":"u","conversation_id":"c","text":"before"},{"id":"1","author":"A","author_id":"u","conversation_id":"c","text":"main"},{"id":"2","author":"A","author_id":"u","conversation_id":"c","text":"after"},{"id":"3","author":"B","author_id":"v","conversation_id":"c","text":"stranger"}]);
    root["thread_has_more"] = json!(true);
    let d = parse_document(&target, &target.canonical_url, &root, &json!({}), 50).unwrap();
    assert_eq!(d.thread.len(), 3);
    let limited = parse_document(&target, &target.canonical_url, &root, &json!({}), 0).unwrap();
    assert!(limited
        .missing_reasons
        .contains(&"thread_limit_reached".into()));
    assert_eq!(limited.completeness, Completeness::Partial);
    let mut client = CdpClient::new(Fake::new(
        json!({"thread_has_more":true,"thread":[{"id":"1","author":"/a"}]}),
        vec![],
        None,
    ));
    let mut ledger = RequestLedger::default();
    let mut roots = Vec::new();
    assert!(!capture_thread(
        &mut client,
        &mut ledger,
        &mut roots,
        ThreadCapture {
            initial: &json!({"thread_has_more":true,"thread":[{"id":"1"}]}),
            max_scrolls: 4,
            secs: 1,
            is_status: true,
            target_id: "1",
            target_handle: Some("a")
        }
    )
    .unwrap());
    assert!(client.transport_mut().outgoing.len() >= 4);
}

#[test]
fn fail_fast_on_auth_challenge_rate_limit_no_retry_and_no_credentials() {
    for (dom, expected) in [
        (json!({"auth":true}), XError::AuthRequired),
        (json!({"challenge":true}), XError::ChallengeDetected),
    ] {
        let mut c = CdpClient::new(Fake::new(dom, vec![], None));
        let e = fetch_url(&mut c, "https://x.com/a/status/1", FetchOptions::default()).unwrap_err();
        assert_eq!(e, expected);
        assert_eq!(c.transport_mut().navigate_count, 1);
        assert!(!e.to_string().contains("auth_token"));
    }
    let mut c = CdpClient::new(Fake::new(json!({}), vec![], Some(429)));
    assert_eq!(
        fetch_url(&mut c, "https://x.com/a/status/1", FetchOptions::default()).unwrap_err(),
        XError::RateLimited
    );
    assert_eq!(c.transport_mut().navigate_count, 1);
    let diagnostics =
        redact("Cookie: auth_token=private; ct0=private\nAuthorization: Bearer secret");
    assert!(!diagnostics.contains("private"));
    assert!(!diagnostics.contains("secret"));
}
#[test]
fn reject_out_of_range_max_scrolls() {
    let mut c = CdpClient::new(Fake::new(json!({}), vec![], None));
    assert_eq!(
        fetch_url(
            &mut c,
            "https://x.com/a/status/1",
            FetchOptions {
                max_scrolls: 200,
                ..FetchOptions::default()
            }
        )
        .unwrap_err(),
        XError::InvalidOption
    );
    assert!(c.transport_mut().outgoing.is_empty());
}

struct Fake {
    incoming: VecDeque<String>,
    outgoing: Vec<String>,
    dom: Value,
    body: Option<Value>,
    status: Option<u16>,
    navigate_count: usize,
}

#[derive(Default)]
struct QuotePipe {
    incoming: VecDeque<String>,
    navigations: usize,
}
impl CdpTransport for QuotePipe {
    fn send_frame(&mut self, frame: &str) -> Result<(), CdpError> {
        let req: Value = serde_json::from_str(frame).unwrap();
        let id = req["id"].as_u64().unwrap();
        match req["method"].as_str().unwrap() {
            "Page.navigate" => {
                self.navigations += 1;
                self.incoming
                    .push_back(json!({"id":id,"result":{"loaderId":"quote-loader"}}).to_string());
                for event in [
                    json!({"method":"Network.requestWillBeSent","params":{"requestId":"q","loaderId":"quote-loader","request":{"url":"https://x.com/i/api/graphql/q/TweetResultByRestId"}}}),
                    json!({"method":"Network.responseReceived","params":{"requestId":"q","loaderId":"quote-loader","response":{"status":200}}}),
                    json!({"method":"Network.loadingFinished","params":{"requestId":"q","loaderId":"quote-loader"}}),
                ] {
                    self.incoming.push_back(event.to_string());
                }
            }
            "Network.getResponseBody" => {
                let body =
                    json!({"tweet":{"rest_id":"77","legacy":{"full_text":"expanded quote body"}}});
                self.incoming
                    .push_back(json!({"id":id,"result":{"body":body.to_string()}}).to_string());
            }
            _ => self
                .incoming
                .push_back(json!({"id":id,"result":{}}).to_string()),
        }
        Ok(())
    }
    fn recv_frame(&mut self, _: Instant) -> Result<String, CdpError> {
        self.incoming.pop_front().ok_or(CdpError::Timeout)
    }
}
impl Fake {
    fn new(dom: Value, _unused: Vec<Value>, status: Option<u16>) -> Self {
        Self {
            incoming: VecDeque::new(),
            outgoing: vec![],
            dom,
            body: None,
            status,
            navigate_count: 0,
        }
    }
}
impl CdpTransport for Fake {
    fn send_frame(&mut self, f: &str) -> Result<(), CdpError> {
        self.outgoing.push(f.into());
        let v: Value = serde_json::from_str(f).unwrap();
        let id = v["id"].as_u64().unwrap();
        let method = v["method"].as_str().unwrap();
        let response = match method {
            "Runtime.evaluate" => {
                json!({"id":id,"result":{"result":{"value":self.dom.to_string()}}})
            }
            "Network.getResponseBody" => {
                json!({"id":id,"result":{"body":self.body.as_ref().unwrap().to_string()}})
            }
            _ => json!({"id":id,"result":{}}),
        };
        self.incoming.push_back(response.to_string());
        if method == "Page.navigate" {
            self.navigate_count += 1;
            if let Some(status) = self.status {
                self.incoming.push_back(json!({"method":"Network.responseReceived","params":{"requestId":"r","response":{"status":status}}}).to_string());
            }
        }
        Ok(())
    }
    fn recv_frame(&mut self, _: Instant) -> Result<String, CdpError> {
        self.incoming.pop_front().ok_or(CdpError::Timeout)
    }
}
