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

#[test]
fn ledger_tracks_network_lifecycle_and_rejects_other_loader_events() {
    let mut ledger = RequestLedger::for_loader(Some("page".into()));
    for event in [
        json!({"method":"Network.requestWillBeSent","params":{"loaderId":"other","requestId":"ignored","request":{"url":"https://x.com/i/api/ignored"}}}),
        json!({"method":"Network.requestWillBeSent","params":{"loaderId":"page","requestId":"r1","request":{"url":"https://x.com/i/api/graphql/query"}}}),
        json!({"method":"Network.responseReceived","params":{"loaderId":"page","requestId":"r1","response":{"status":200}}}),
        json!({"method":"Network.loadingFinished","params":{"loaderId":"page","requestId":"r1"}}),
        json!({"method":"Network.loadingFailed","params":{"loaderId":"page","requestId":"r2"}}),
        json!({"method":"Runtime.consoleAPICalled","params":{"loaderId":"page"}}),
    ] {
        ledger.on_event(&event);
    }
    assert!(!ledger.request_urls.contains_key("ignored"));
    assert_eq!(
        ledger.request_urls["r1"],
        "https://x.com/i/api/graphql/query"
    );
    assert_eq!(ledger.response_status["r1"], 200);
    assert!(ledger.finished.contains("r1"));
    assert!(ledger.failed.contains("r2"));
    assert!(RequestLedger::is_x_api_url("https://x.com/graphql/a"));
    assert!(RequestLedger::is_x_api_url("https://x.com/i/api/a"));
    assert!(!RequestLedger::is_x_api_url("https://x.com/home"));
    ledger.on_event(&json!({"method":"Network.loadingFinished","params":{}}));
}

#[test]
fn author_quote_and_handle_helpers_resolve_safe_fallbacks() {
    assert_eq!(canonical_handle("/@Alice/"), "alice");
    assert_eq!(
        target_author_handle(&[], "1", "https://x.com/Alice/status/1"),
        Some("Alice".into())
    );
    assert_eq!(
        target_author_handle(&[], "1", "https://x.com/i/web/status/1"),
        None
    );
    let root = json!({"tweet":{"rest_id":"1","legacy":{"full_text":"main"},"quoted_status_result":{"result":{"rest_id":"2","legacy":{"is_expandable":true,"full_text":"short"}}}}});
    assert_eq!(
        truncated_quote(&root, "1"),
        Some(("https://x.com/i/web/status/2".into(), "2".into()))
    );
    assert_eq!(truncated_quote(&root, "missing"), None);
    let non_expandable = json!({"tweet":{"rest_id":"1","legacy":{"quoted_status_result":{"result":{"rest_id":"2","legacy":{"full_text":"complete"}}}}}});
    assert_eq!(truncated_quote(&non_expandable, "1"), None);
}

#[test]
fn parsing_preserves_fallback_text_and_marks_unavailable_media_and_empty_content() {
    let target = normalize_url("https://x.com/a/status/1").unwrap();
    let fallback = parse_document(
        &target,
        "source",
        &json!({}),
        &json!({"text":"DOM text","title":""}),
        50,
    )
    .unwrap();
    assert_eq!(fallback.text, "DOM text");
    assert_eq!(fallback.author, "Unknown author");
    assert_eq!(fallback.title, "Unknown author: DOM text");
    assert!(fallback
        .missing_reasons
        .contains(&"graphql_data_unavailable".into()));

    let with_bad_media = json!({"legacy":{"entities":{"urls":[{"expanded_url":"https://example.org"}]}},"tweet":{"rest_id":"1","legacy":{"full_text":"body","entities":{"urls":[{"display_url":"missing-expanded"},{"expanded_url":"https://example.org"}],"media":[{"type":"photo","media_url_https":"blob:gone"},{"type":"video","video_info":{"variants":[{"content_type":"video/webm","url":"https://video.invalid/a"}]}}]}}}});
    let parsed = parse_document(
        &target,
        "source",
        &with_bad_media,
        &json!({"title":"Page title"}),
        50,
    )
    .unwrap();
    assert_eq!(parsed.title, "Page title");
    assert_eq!(parsed.links.len(), 1);
    assert!(parsed.media.is_empty());
    assert!(parsed
        .missing_reasons
        .contains(&"media_url_unavailable".into()));
    assert_eq!(parsed.aspect_status.links, AspectState::Complete);
    assert!(matches!(
        parse_document(&target, "source", &json!({}), &json!({}), 50),
        Err(XError::Failed)
    ));
}

#[test]
fn thread_helpers_filter_authors_and_reconstruct_graph_edges() {
    let explicit = thread_items(
        &json!({"thread":[{"author":"A","id":"1","text":"first"},{"author":"B","id":"2"},{"author":"A","id":"3"}]}),
        "A",
        "1",
    );
    assert_eq!(explicit.len(), 2);
    assert_eq!(explicit[0].id, "1");
    let nested = json!({"entries":[
        {"rest_id":"1","legacy":{"full_text":"first","user_id_str":"u","conversation_id_str":"c"}},
        {"rest_id":"2","legacy":{"full_text":"middle","user_id_str":"u","conversation_id_str":"c","in_reply_to_status_id_str":"1"}},
        {"rest_id":"3","legacy":{"full_text":"last","user_id_str":"u","conversation_id_str":"c","in_reply_to_status_id_str":"2"}}
    ]});
    let target = json!({"rest_id":"2","legacy":{"full_text":"middle","user_id_str":"u","conversation_id_str":"c","in_reply_to_status_id_str":"1"}});
    let full = json!({"data":{"target":target,"other":nested}});
    let items = thread_items(&full, "A", "2");
    assert_eq!(
        items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
        ["1", "2", "3"]
    );
    let mut out = std::collections::HashMap::new();
    collect_thread_candidates(
        &json!([null, {"legacy":{"id_str":"ignored"}}]),
        "u",
        "c",
        &mut out,
    );
    assert!(out.is_empty());
    assert!(find_tweet(&json!([{"rest_id":"2","legacy":{}}]), "2").is_some());
    assert!(find_tweet(&json!({"tweet":{"rest_id":"9"}}), "9").is_none());
}

#[test]
fn capture_thread_handles_disabled_zero_budget_natural_stop_and_author_boundary() {
    let mut client = CdpClient::new(Fake::new(json!({"thread":[]}), vec![], None));
    let mut ledger = RequestLedger::default();
    let mut roots = Vec::new();
    let initial = json!({"thread":[]});
    assert!(!capture_thread(
        &mut client,
        &mut ledger,
        &mut roots,
        ThreadCapture {
            initial: &initial,
            max_scrolls: 10,
            secs: 1,
            is_status: false,
            target_id: "1",
            target_handle: None,
        }
    )
    .unwrap());
    assert!(capture_thread(
        &mut client,
        &mut ledger,
        &mut roots,
        ThreadCapture {
            initial: &initial,
            max_scrolls: 0,
            secs: 1,
            is_status: true,
            target_id: "1",
            target_handle: None,
        }
    )
    .unwrap());

    client.transport_mut().dom =
        json!({"thread":[{"id":"1","author":"/Alice"},{"id":"2","author":"/Bob"}]});
    assert!(!capture_thread(
        &mut client,
        &mut ledger,
        &mut roots,
        ThreadCapture {
            initial: &initial,
            max_scrolls: 2,
            secs: 1,
            is_status: true,
            target_id: "1",
            target_handle: Some("alice"),
        }
    )
    .unwrap());
    assert_eq!(client.transport_mut().outgoing.len(), 4);
}

#[test]
fn parse_document_classifies_complete_and_truncated_quotes_and_article_urls() {
    let status = normalize_url("https://x.com/a/status/1").unwrap();
    let complete = json!({"tweet":{"rest_id":"1","legacy":{"full_text":"main"},"quoted_status_result":{"result":{"rest_id":"2","legacy":{"full_text":"quoted"}}}}});
    let parsed = parse_document(&status, "source", &complete, &json!({}), 50).unwrap();
    assert_eq!(parsed.aspect_status.quote, AspectState::Complete);
    assert_eq!(parsed.quote.unwrap().text.as_deref(), Some("quoted"));

    let truncated = json!({"tweet":{"rest_id":"1","legacy":{"full_text":"main"},"quoted_status_result":{"result":{"rest_id":"2","legacy":{"is_expandable":true,"full_text":"short"}}}}});
    let parsed = parse_document(&status, "source", &truncated, &json!({}), 50).unwrap();
    assert_eq!(parsed.aspect_status.quote, AspectState::Partial);
    assert!(parsed
        .missing_reasons
        .contains(&"quoted_content_truncated".into()));

    let article = normalize_url("https://x.com/i/article/7").unwrap();
    let body = json!({"article":{"media":[{"id":null,"url":"https://pbs.twimg.com/anonymous.jpg"},{"id":"bad","kind":"image","url":"blob:missing"}]}});
    let dom = json!({"article":true,"text":"Article body","blocks":[{"kind":"image","url":"blob:block"},{"kind":"image","url":"https://pbs.twimg.com/inline.jpg"}]});
    let parsed = parse_document(&article, "article source", &body, &dom, 50).unwrap();
    assert_eq!(parsed.aspect_status.article, AspectState::Complete);
    assert_eq!(parsed.unmatched_media.len(), 1);
    assert_eq!(parsed.unmatched_media[0].kind, "image");
    assert_eq!(parsed.article_blocks[0].url, None);
    assert!(parsed
        .missing_reasons
        .contains(&"media_url_unavailable".into()));
}

#[test]
fn author_resolution_prefers_graphql_and_quote_uses_legacy_identifier() {
    let roots = [
        json!({"tweet":{"rest_id":"1","core":{"user_results":{"result":{"legacy":{"screen_name":"GraphName"}}}},"legacy":{"user_screen_name":"LegacyName"}}}),
    ];
    assert_eq!(
        target_author_handle(&roots, "1", "https://x.com/source/status/1"),
        Some("GraphName".into())
    );
    let legacy = [json!({"tweet":{"rest_id":"1","legacy":{"user_screen_name":"LegacyName"}}})];
    assert_eq!(
        target_author_handle(&legacy, "1", "https://x.com/source/status/1"),
        Some("LegacyName".into())
    );
    let quote = json!({"tweet":{"rest_id":"1","legacy":{"full_text":"main"},"quoted_status_result":{"result":{"legacy":{"id_str":"legacy-quote","is_expandable":true}}}}});
    assert_eq!(
        truncated_quote(&quote, "1"),
        Some((
            "https://x.com/i/web/status/legacy-quote".into(),
            "legacy-quote".into()
        ))
    );
}

struct QuoteFailurePipe {
    incoming: VecDeque<String>,
    state: Value,
    response_status: Option<u64>,
}
impl CdpTransport for QuoteFailurePipe {
    fn send_frame(&mut self, frame: &str) -> Result<(), CdpError> {
        let request: Value = serde_json::from_str(frame).unwrap();
        let id = request["id"].as_u64().unwrap();
        let method = request["method"].as_str().unwrap();
        self.incoming.push_back(json!({"id":id,"result":{"loaderId":"quote-loader","result":{"value":self.state.to_string()}}}).to_string());
        if method == "Page.navigate" {
            if let Some(status) = self.response_status {
                self.incoming.push_back(json!({"method":"Network.responseReceived","params":{"loaderId":"quote-loader","response":{"status":status}}}).to_string());
            }
        }
        Ok(())
    }
    fn recv_frame(&mut self, _: Instant) -> Result<String, CdpError> {
        self.incoming.pop_front().ok_or(CdpError::Timeout)
    }
}

#[test]
fn quote_fetch_stops_on_auth_challenge_and_rate_limit_states() {
    for (state, status, expected) in [
        (json!({"auth":true}), None, XError::AuthRequired),
        (json!({"challenge":true}), None, XError::ChallengeDetected),
        (json!({}), Some(429), XError::RateLimited),
    ] {
        let mut client = CdpClient::new(QuoteFailurePipe {
            incoming: VecDeque::new(),
            state,
            response_status: status,
        });
        assert_eq!(
            fetch_quote_depth1(&mut client, "https://x.com/i/web/status/2", "2", 1).unwrap_err(),
            expected
        );
    }
}

#[test]
fn recursive_thread_capture_avoids_wrong_conversations_and_cycles() {
    let root = json!({"tweet":{"rest_id":"2","legacy":{"full_text":"target","user_id_str":"u","conversation_id_str":"c","in_reply_to_status_id_str":"1"}},"entries":[
        {"rest_id":"1","legacy":{"full_text":"parent","user_id_str":"u","conversation_id_str":"c","in_reply_to_status_id_str":"2"}},
        {"rest_id":"3","legacy":{"full_text":"wrong user","user_id_str":"other","conversation_id_str":"c"}},
        {"rest_id":"4","legacy":{"full_text":"wrong conversation","user_id_str":"u","conversation_id_str":"other"}}
    ]});
    let items = thread_items(&root, "author", "2");
    assert_eq!(
        items
            .iter()
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>(),
        ["1", "2"]
    );
    assert!(thread_items(
        &json!({"tweet":{"rest_id":"2","legacy":{"full_text":"text"}}}),
        "author",
        "2"
    )
    .is_empty());
}

struct CapturePipe {
    incoming: VecDeque<String>,
    tweets: VecDeque<Value>,
    dom: Value,
    status: u64,
}

impl CdpTransport for CapturePipe {
    fn send_frame(&mut self, frame: &str) -> Result<(), CdpError> {
        let request: Value = serde_json::from_str(frame).unwrap();
        let id = request["id"].as_u64().unwrap();
        let method = request["method"].as_str().unwrap();
        let result = match method {
            "Page.navigate" => json!({"loaderId":"loader"}),
            "Network.getResponseBody" => {
                json!({"body":self.tweets.pop_front().unwrap_or(Value::Null).to_string()})
            }
            "Runtime.evaluate" => json!({"result":{"value":self.dom.to_string()}}),
            _ => json!({}),
        };
        self.incoming
            .push_back(json!({"id":id,"result":result}).to_string());
        if method == "Page.navigate" {
            for event in [
                json!({"method":"Network.requestWillBeSent","params":{"requestId":"request","loaderId":"loader","request":{"url":"https://x.com/i/api/graphql/tweet"}}}),
                json!({"method":"Network.responseReceived","params":{"requestId":"request","loaderId":"loader","response":{"status":self.status}}}),
                json!({"method":"Network.loadingFinished","params":{"requestId":"request","loaderId":"loader"}}),
            ] {
                self.incoming.push_back(event.to_string());
            }
        }
        Ok(())
    }
    fn recv_frame(&mut self, _: Instant) -> Result<String, CdpError> {
        self.incoming.pop_front().ok_or(CdpError::Timeout)
    }
}

fn capture_client(status: u64, tweet: Value) -> CdpClient<CapturePipe> {
    CdpClient::new(CapturePipe {
        incoming: VecDeque::new(),
        tweets: [tweet].into(),
        dom: json!({"title":"Fixture title","text":"DOM body","thread":[],"thread_has_more":false}),
        status,
    })
}

#[test]
fn fetch_url_consumes_finished_graphql_response_and_renders_dom_fallback() {
    let tweet = json!({"tweet":{"rest_id":"1","legacy":{"full_text":"GraphQL body","entities":{"urls":[]},"extended_entities":{"media":[]}}}});
    let mut client = capture_client(200, tweet);
    let document = fetch_url(
        &mut client,
        "https://x.com/a/status/1",
        FetchOptions {
            max_scrolls: 3,
            timeout_secs: 2,
        },
    )
    .unwrap();
    assert_eq!(document.text, "GraphQL body");
    assert_eq!(document.title, "Fixture title");
    assert_eq!(document.completeness, Completeness::Full);
    assert_eq!(client.transport_mut().incoming.len(), 0);
}

#[test]
fn fetch_url_refuses_rate_limited_responses_before_reading_private_content() {
    let mut client = capture_client(429, json!({}));
    assert_eq!(
        fetch_url(
            &mut client,
            "https://x.com/a/status/1",
            FetchOptions {
                max_scrolls: 1,
                timeout_secs: 1
            }
        )
        .unwrap_err(),
        XError::RateLimited
    );
}

#[test]
fn fetch_url_completes_quote_from_its_separate_request_ledger() {
    let main = json!({"tweet":{"rest_id":"1","legacy":{"full_text":"main"},"quoted_status_result":{"result":{"rest_id":"2","legacy":{"is_expandable":true,"full_text":"short"}}}}});
    let quote = json!({"tweet":{"rest_id":"2","legacy":{"full_text":"complete quoted body"}}});
    let mut client = capture_client(200, main.clone());
    client.transport_mut().tweets.push_back(quote);
    let document = fetch_url(
        &mut client,
        "https://x.com/a/status/1",
        FetchOptions {
            max_scrolls: 2,
            timeout_secs: 2,
        },
    )
    .unwrap();
    assert_eq!(
        document.quote.as_ref().and_then(|q| q.text.as_deref()),
        Some("complete quoted body")
    );
    assert_eq!(document.aspect_status.quote, AspectState::Complete);
}

#[test]
fn fetch_url_marks_warning_pages_and_graphql_free_dom_thread_limits() {
    let mut warning = capture_client(200, json!({}));
    warning.transport_mut().dom["warning"] = json!(true);
    assert_eq!(
        fetch_url(
            &mut warning,
            "https://x.com/a/status/1",
            FetchOptions {
                max_scrolls: 1,
                timeout_secs: 1
            }
        )
        .unwrap_err(),
        XError::ChallengeDetected
    );

    let fixture = json!({"tweet":{"rest_id":"1","legacy":{"full_text":"DOM fallback fixture"}}});
    let mut dom_only = capture_client(200, Value::Null);
    dom_only.transport_mut().dom["fixture"] = fixture;
    dom_only.transport_mut().dom["thread_has_more"] = json!(true);
    let document = fetch_url(
        &mut dom_only,
        "https://x.com/a/status/1",
        FetchOptions {
            max_scrolls: 0,
            timeout_secs: 1,
        },
    )
    .unwrap();
    assert_eq!(document.text, "DOM fallback fixture");
    assert!(document
        .missing_reasons
        .contains(&"thread_limit_reached".into()));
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
