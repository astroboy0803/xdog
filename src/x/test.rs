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
        "https://x.com/name/status/123"
    );
    assert_eq!(
        normalize_url("https://x.com/i/web/status/123?s=4")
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

#[test]
fn debug_summary_is_compact_redacted_and_omits_query_strings() {
    let mut ledger = RequestLedger::default();
    ledger.request_urls.insert(
        "api".into(),
        "https://api.x.com/graphql/id/TweetDetail?variables=private".into(),
    );
    ledger.response_status.insert("api".into(), 200);
    ledger
        .request_urls
        .insert("other".into(), "https://x.com/home".into());
    ledger.finished.insert("api".into());
    let summary = debug_summary(
        &json!({
            "url":"https://x.com/name/status/1?auth_token=private&variables=raw-graphql",
            "title":"Public title Cookie: private-cookie",
            "text":"公開文",
            "body_head":"Visible text Authorization: Bearer private-token"
        }),
        &ledger,
        true,
        2,
        &["partial_content".into()],
    );
    assert_eq!(summary["location"], "https://x.com/name/status/1");
    assert_eq!(summary["seen_api"], true);
    assert_eq!(summary["api_requests"], 1);
    assert_eq!(summary["finished"], 1);
    assert_eq!(summary["api_ops"], json!(["TweetDetail:200:finished"]));
    assert_eq!(summary["roots"], 2);
    assert_eq!(summary["dom_text_len"], 3);
    assert_eq!(summary["dom_body_head"], "Visible text [redacted]");
    assert_eq!(summary["missing"], json!(["partial_content"]));
    let line = summary.to_string();
    for private in ["private", "raw-graphql", "Cookie", "Authorization"] {
        assert!(!line.contains(private), "diagnostic leaked {private}");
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
fn parses_visibility_wrappers_and_top_level_note_tweet_entities() {
    let mut root = doc_root();
    root["tweet"] = json!({
        "__typename":"TweetWithVisibilityResults",
        "tweet":{
            "rest_id":"1",
            "legacy":{"id_str":"1","full_text":"short","entities":{"urls":[]},"extended_entities":{"media":[]}},
            "note_tweet":{"note_tweet_results":{"result":{
                "text":"full top-level note",
                "is_expandable":false,
                "entity_set":{"urls":[{"expanded_url":"https://example.net/expanded","display_url":"example.net"}]}
            }}}
        }
    });
    root["tweet"]["tweet"]["quoted_status_result"]["result"] = json!({
        "__typename":"TweetWithVisibilityResults",
        "tweet":{"rest_id":"77","legacy":{"id_str":"77","full_text":"quoted text","entities":{"urls":[]}}}
    });
    let target = normalize_url("https://x.com/a/status/1").unwrap();
    let document = parse_document(&target, &target.canonical_url, &root, &json!({}), 50).unwrap();
    assert_eq!(document.text, "full top-level note");
    assert_eq!(document.aspect_status.note_tweet, AspectState::Complete);
    assert_eq!(document.links.len(), 1);
    assert_eq!(document.links[0].url, "https://example.net/expanded");
    let quote = document.quote.unwrap();
    assert_eq!(quote.url.as_deref(), Some("https://x.com/i/web/status/77"));
    assert_eq!(quote.text.as_deref(), Some("quoted text"));
    assert_eq!(quote.state, AspectState::Complete);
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
            .and_then(|capture| capture.text),
        Some("expanded quote body".to_owned())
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
    for url in [
        "https://x.com/i/api/graphql/hash/TweetDetail?variables=%7B%7D",
        "https://x.com/i/api/graphql/hash/TweetResultByRestId?variables=%7B%7D",
        "https://x.com/i/api/graphql/hash/ArticleEntityResultByRestId?variables=%7B%7D",
        "https://api.x.com/graphql/hash/ArticleLandingPage?variables=%7B%7D",
        "https://api.twitter.com/i/api/graphql/hash/Article?variables=%7B%7D",
        "https://x.com/graphql/a",
        "https://api.x.com/i/api/2/timeline/conversation/123.json?variables=%7B%7D",
    ] {
        assert!(RequestLedger::is_x_api_url(url), "{url}");
    }
    assert!(!RequestLedger::is_x_api_url("https://x.com/home"));
    assert!(!RequestLedger::is_x_api_url(
        "https://x.com.evil.test/i/api/graphql/x"
    ));
    assert!(!RequestLedger::is_x_api_url("http://x.com/i/api/graphql/x"));
    assert!(!RequestLedger::is_x_api_url(
        "https://x.com/i/api/2/stream/statuses.json"
    ));
    assert!(!RequestLedger::is_x_api_url(
        "https://api.x.com/i/api/1.1/statuses/filter.json?track=keyword"
    ));
    assert!(!RequestLedger::is_x_api_url(
        "https://api.x.com/i/api/1.1/statuses/sample.json"
    ));
    assert!(!RequestLedger::is_x_api_url(
        "https://x.com/i/api/2/notifications"
    ));
    assert!(is_core_x_data_url(
        "https://x.com/i/api/graphql/hash/TweetDetail?variables=%7B%7D"
    ));
    assert!(is_core_x_data_url(
        "https://api.x.com/graphql/hash/ArticleEntityResultByRestId?variables=%7B%7D"
    ));
    assert!(!is_core_x_data_url(
        "https://x.com/i/api/graphql/hash/UserByScreenName?variables=%7B%7D"
    ));
    assert!(!is_core_x_data_url(
        "https://evil.example/i/api/graphql/hash/TweetDetail"
    ));
    assert!(is_core_x_data_url(
        "https://api.x.com/i/api/2/timeline/conversation/123.json?cursor=private"
    ));
    assert!(is_core_x_data_url(
        "https://x.com/i/api/2/timeline/home.json?count=20"
    ));
    assert!(!is_core_x_data_url(
        "https://api.x.com/i/api/2/users/123.json"
    ));
    ledger.on_event(&json!({"method":"Network.loadingFinished","params":{}}));
}

#[test]
fn main_frame_redirect_replaces_loader_before_network_events_are_filtered() {
    let mut ledger = RequestLedger::for_loader(Some("initial-loader".into()));
    ledger.on_main_frame_navigated(
        &json!({"method":"Page.frameNavigated","params":{"frame":{"id":"main","loaderId":"redirected-loader","url":"https://x.com/a/status/1"}}}),
        Some("main"),
    );
    assert_eq!(ledger.loader_id.as_deref(), Some("redirected-loader"));
    ledger.on_event(&json!({"method":"Network.requestWillBeSent","params":{"loaderId":"redirected-loader","requestId":"redirected-request","request":{"url":"https://api.x.com/graphql/hash/TweetDetail?variables=%7B%7D"}}}));
    assert!(ledger.request_urls.contains_key("redirected-request"));

    ledger.on_main_frame_navigated(
        &json!({"method":"Page.frameNavigated","params":{"frame":{"id":"child","parentId":"main","loaderId":"child-loader"}}}),
        Some("main"),
    );
    assert_eq!(ledger.loader_id.as_deref(), Some("redirected-loader"));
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
fn parses_rest_v2_timeline_tweet_users_and_thread_without_legacy() {
    let target = normalize_url("https://x.com/example_author/status/100").unwrap();
    let root = json!({"globalObjects":{
        "tweets":{
            "99":{"id_str":"99","full_text":"Earlier post","user_id_str":"u1","conversation_id_str":"99","in_reply_to_status_id_str":null},
            "100":{"id_str":"100","full_text":"Timeline main post","user_id_str":"u1","conversation_id_str":"99","in_reply_to_status_id_str":"99","entities":{"urls":[]},"extended_entities":{"media":[]}},
            "101":{"id_str":"101","text":"Later post","user_id_str":"u1","conversation_id_str":"99","in_reply_to_status_id_str":"100"}
        },
        "users":{"u1":{"id_str":"u1","screen_name":"example_author"}}
    }});

    let found = find_tweet(&root, "100").unwrap();
    assert_eq!(found["full_text"], "Timeline main post");
    let parsed = parse_document(&target, &target.canonical_url, &root, &json!({}), 50).unwrap();
    assert_eq!(parsed.text, "Timeline main post");
    assert_eq!(parsed.author, "example_author");
    assert_eq!(
        parsed
            .thread
            .iter()
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>(),
        ["99", "100", "101"]
    );
    assert_eq!(parsed.completeness, Completeness::Full);
}

#[test]
fn parses_ssr_dom_author_images_and_external_links_when_api_fields_are_missing() {
    let target = normalize_url("https://x.com/example_author/status/1").unwrap();
    let root = json!({"tweet":{"rest_id":"1","legacy":{"id_str":"1","full_text":"SSR post","entities":{"urls":[]},"extended_entities":{"media":[]}}}});
    let dom = json!({
        "title":"X 上的 SSR Author：「SSR post」 / X",
        "author":"SSR Author",
        "media":[
            {"url":"https://pbs.twimg.com/media/photo-a.jpg?format=jpg&name=small","alt":"Diagram"},
            {"url":"https://pbs.twimg.com/media/photo-a.jpg?format=jpg&name=large","alt":"Duplicate"},
            {"url":"https://pbs.twimg.com/profile_images/avatar.jpg","alt":"Avatar"},
            {"url":"https://pbs.twimg.com/emoji/emoji.jpg","alt":"Emoji"}
        ],
        "links":[
            {"url":"https://example.org/article","display_url":"example.org/article"},
            {"url":"https://x.com/example_author","display_url":"x.com/example_author"},
            {"url":"http://example.org/insecure","display_url":"example.org/insecure"}
        ]
    });

    let document = parse_document(&target, &target.canonical_url, &root, &dom, 50).unwrap();
    assert_eq!(document.author, "SSR Author");
    assert_eq!(document.media.len(), 1);
    assert_eq!(
        document.media[0].url,
        "https://pbs.twimg.com/media/photo-a.jpg?format=jpg&name=orig"
    );
    assert_eq!(document.media[0].alt_text.as_deref(), Some("Diagram"));
    assert_eq!(document.aspect_status.media, AspectState::Complete);
    assert_eq!(document.links.len(), 1);
    assert_eq!(document.links[0].url, "https://example.org/article");

    let mut title_only = dom.clone();
    title_only.as_object_mut().unwrap().remove("author");
    let title_document =
        parse_document(&target, &target.canonical_url, &root, &title_only, 50).unwrap();
    assert_eq!(title_document.author, "SSR Author");
    assert_eq!(
        author_from_title("Example Author on X: a post"),
        Some("Example Author")
    );
}

#[test]
fn ssr_quote_metadata_is_preserved_and_rejects_the_outer_post_id() {
    let target = normalize_url("https://x.com/example_author/status/1").unwrap();
    let quote_dom = json!({"quote":{"id":"2","url":"https://x.com/i/article/2","text":"Quoted article preview","has_article_or_more":true}});
    assert_eq!(
        dom_quote_target(&quote_dom, "1"),
        Some(("https://x.com/i/article/2".into(), "2".into()))
    );
    assert_eq!(dom_quote_target(&quote_dom, "2"), None);
    let parsed = parse_document(
        &target,
        &target.canonical_url,
        &json!({"tweet":{"rest_id":"1","legacy":{"full_text":"Outer commentary"}}}),
        &quote_dom,
        50,
    )
    .unwrap();
    let quote = parsed.quote.unwrap();
    assert_eq!(quote.url.as_deref(), Some("https://x.com/i/article/2"));
    assert_eq!(quote.text.as_deref(), Some("Quoted article preview"));
    assert_eq!(quote.state, AspectState::Partial);
    assert!(graphql_quote_missing(
        &json!({"tweet":{"rest_id":"1","legacy":{"full_text":"Outer commentary"}}}),
        "1"
    ));
    assert!(contains_tombstone(
        &json!({"data":{"tweet_results":{"result":{"__typename":"TweetTombstone"}}}})
    ));
    let mut unavailable_doc = parse_document(
        &target,
        &target.canonical_url,
        &json!({"tweet":{"rest_id":"1","legacy":{"full_text":"Outer commentary"}}}),
        &quote_dom,
        50,
    )
    .unwrap();
    mark_quote_unavailable(&mut unavailable_doc, "https://x.com/i/article/2");
    assert_eq!(
        unavailable_doc.quote.as_ref().unwrap().state,
        AspectState::Unavailable
    );
    assert_eq!(
        unavailable_doc.quote.as_ref().unwrap().url.as_deref(),
        Some("https://x.com/i/article/2")
    );
}

#[test]
fn dom_fallback_expression_includes_article_language_and_clean_article_selectors() {
    let mut client = capture_client(200, json!({}));
    let _ = fetch_url(
        &mut client,
        "https://x.com/a/status/1",
        FetchOptions {
            max_scrolls: 0,
            timeout_secs: 1,
            quiet_ms: 1,
        },
    );
    let expression = client
        .transport_mut()
        .outgoing
        .iter()
        .find_map(|frame| {
            let frame: Value = serde_json::from_str(frame).ok()?;
            if frame["method"] == "Runtime.evaluate"
                && frame
                    .pointer("/params/expression")?
                    .as_str()?
                    .contains("body_head")
            {
                frame
                    .pointer("/params/expression")?
                    .as_str()
                    .map(str::to_owned)
            } else {
                None
            }
        })
        .unwrap();
    for selector in [
        "twitterArticleRichTextView",
        "tweetText",
        "main article",
        "[lang]",
        "role=\"group\"",
        "[data-testid=\"User-Name\"]",
        "pbs.twimg.com/media/",
        "profile_images",
        "emoji/",
        "a[href^=\"https://\"]",
        "on X:",
        "style,script,noscript,svg",
        "text:cleanRichText?.innerText",
        "[role=\"link\"]",
        "has_article_or_more",
        "quoteCard.remove()",
        "targetId='1'",
        "const quote=quoteNode?",
        "quote,text:cleanRichText",
        "cleanTweetText?.innerText",
    ] {
        assert!(expression.contains(selector), "missing selector {selector}");
    }
    let removal = expression
        .find("querySelectorAll('style,script,noscript,svg')")
        .unwrap();
    let text_read = expression
        .find("const articleText=cleanRichText?.innerText")
        .unwrap();
    let language_text_read = expression.find("const langText=cleanArticle?").unwrap();
    assert!(
        removal < text_read,
        "article text is read before style cleanup"
    );
    assert!(
        removal < language_text_read,
        "article language text is read before style cleanup"
    );
    let quote_removal = expression.find("quoteCard.remove()").unwrap();
    assert!(
        quote_removal < language_text_read,
        "quote text remains in the outer article text"
    );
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
fn capture_thread_skips_remote_body_error_and_reads_the_next_graphql_body() {
    let mut client = CdpClient::new(ThreadBodyPipe::default());
    let mut ledger = RequestLedger::for_loader(Some("loader".into()));
    for (id, url) in [
        ("lost", "https://x.com/i/api/graphql/OPTIONS"),
        ("good", "https://api.x.com/graphql/hash/TweetDetail"),
    ] {
        ledger.request_urls.insert(id.into(), url.into());
        ledger.finished.insert(id.into());
    }
    let mut roots = Vec::new();
    assert!(capture_thread(
        &mut client,
        &mut ledger,
        &mut roots,
        ThreadCapture {
            initial: &json!({"thread":[]}),
            max_scrolls: 1,
            secs: 1,
            is_status: true,
            target_id: "1",
            target_handle: None,
        }
    )
    .unwrap());
    assert_eq!(roots, vec![json!({"thread_payload":"available"})]);
    assert_eq!(ledger.body_attempted.len(), 2);
}

#[derive(Default)]
struct ThreadBodyPipe {
    incoming: VecDeque<String>,
}
impl CdpTransport for ThreadBodyPipe {
    fn send_frame(&mut self, frame: &str) -> Result<(), CdpError> {
        let request: Value = serde_json::from_str(frame).unwrap();
        let id = request["id"].as_u64().unwrap();
        let response = match request["method"].as_str().unwrap() {
            "Network.getResponseBody" if request["params"]["requestId"] == "lost" => {
                json!({"id":id,"error":{"code":-32000,"message":"No resource with given identifier found"}})
            }
            "Network.getResponseBody" => {
                json!({"id":id,"result":{"body":"{\"thread_payload\":\"available\"}"}})
            }
            "Runtime.evaluate" => json!({"id":id,"result":{"result":{"value":"{\"thread\":[]}"}}}),
            _ => json!({"id":id,"result":{}}),
        };
        self.incoming.push_back(response.to_string());
        Ok(())
    }
    fn recv_frame(&mut self, _: Instant) -> Result<String, CdpError> {
        self.incoming.pop_front().ok_or(CdpError::Timeout)
    }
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
        (
            json!({"url":"chrome-error://chromewebdata/?private=1"}),
            None,
            XError::Cdp("page_load_failed: chrome-error://chromewebdata/".into()),
        ),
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
    let mut unavailable = CdpClient::new(QuoteFailurePipe {
        incoming: VecDeque::new(),
        state: json!({"url":"https://x.com/i/article/2","unavailable":true}),
        response_status: None,
    });
    assert!(
        fetch_quote_depth1(&mut unavailable, "https://x.com/i/article/2", "2", 1)
            .unwrap()
            .is_none()
    );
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
    outgoing: Vec<String>,
    tweets: VecDeque<Value>,
    dom: Value,
    status: u64,
    core_url: String,
}

impl CdpTransport for CapturePipe {
    fn send_frame(&mut self, frame: &str) -> Result<(), CdpError> {
        self.outgoing.push(frame.into());
        let request: Value = serde_json::from_str(frame).unwrap();
        let id = request["id"].as_u64().unwrap();
        let method = request["method"].as_str().unwrap();
        if method == "Network.getResponseBody" && request["params"]["requestId"] == "lost" {
            self.incoming.push_back(json!({"id":id,"error":{"code":-32000,"message":"No resource with given identifier found"}}).to_string());
            return Ok(());
        }
        let result = match method {
            "Page.navigate" => json!({"loaderId":"initial-loader","frameId":"main-frame"}),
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
                json!({"method":"Page.frameNavigated","params":{"frame":{"id":"main-frame","loaderId":"redirected-loader","url":"https://x.com/a/status/1"}}}),
                json!({"method":"Network.requestWillBeSent","params":{"requestId":"stale","loaderId":"initial-loader","request":{"url":"https://x.com/i/api/graphql/stale"}}}),
                json!({"method":"Network.requestWillBeSent","params":{"requestId":"lost","loaderId":"redirected-loader","request":{"url":"https://api.x.com/i/api/graphql/options"}}}),
                json!({"method":"Network.requestWillBeSent","params":{"requestId":"pending","loaderId":"redirected-loader","request":{"url":"https://x.com/i/api/graphql/hash/UserByScreenName?variables=%7B%7D"}}}),
                json!({"method":"Network.requestWillBeSent","params":{"requestId":"background-core","loaderId":"redirected-loader","request":{"url":"https://api.x.com/i/api/2/timeline/home.json?cursor=background"}}}),
                json!({"method":"Network.requestWillBeSent","params":{"requestId":"stream","loaderId":"redirected-loader","request":{"url":"https://api.x.com/i/api/2/stream/statuses.json"}}}),
                json!({"method":"Network.requestWillBeSent","params":{"requestId":"request","loaderId":"redirected-loader","request":{"url":self.core_url}}}),
                json!({"method":"Network.responseReceived","params":{"requestId":"lost","loaderId":"redirected-loader","response":{"status":self.status}}}),
                json!({"method":"Network.loadingFinished","params":{"requestId":"lost","loaderId":"redirected-loader"}}),
                json!({"method":"Network.responseReceived","params":{"requestId":"request","loaderId":"redirected-loader","response":{"status":self.status}}}),
                json!({"method":"Network.loadingFinished","params":{"requestId":"request","loaderId":"redirected-loader"}}),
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
    capture_client_for_core(
        status,
        tweet,
        "https://x.com/i/api/graphql/hash/TweetDetail?variables=%7B%7D",
    )
}

fn capture_client_for_core(status: u64, tweet: Value, core_url: &str) -> CdpClient<CapturePipe> {
    CdpClient::new(CapturePipe {
        incoming: VecDeque::new(),
        outgoing: Vec::new(),
        tweets: [tweet].into(),
        dom: json!({"title":"Fixture title","text":"DOM body","thread":[],"thread_has_more":false}),
        status,
        core_url: core_url.into(),
    })
}

#[test]
fn fetch_url_consumes_finished_graphql_response_and_renders_dom_fallback() {
    let tweet = json!({"tweet":{"rest_id":"1","legacy":{"full_text":"GraphQL body","entities":{"urls":[]},"extended_entities":{"media":[]}}}});
    let mut client = capture_client(200, tweet);
    let started = Instant::now();
    let document = fetch_url(
        &mut client,
        "https://x.com/a/status/1",
        FetchOptions {
            max_scrolls: 3,
            timeout_secs: 2,
            quiet_ms: 1,
        },
    )
    .unwrap();
    assert_eq!(document.text, "GraphQL body");
    assert_eq!(document.title, "Fixture title");
    assert_eq!(document.completeness, Completeness::Full);
    assert!(started.elapsed() < std::time::Duration::from_millis(500));
    assert!(client.transport_mut().outgoing.iter().any(|frame| {
        serde_json::from_str::<Value>(frame).is_ok_and(|frame| {
            frame["method"] == "Runtime.evaluate"
                && frame["params"]["expression"]
                    .as_str()
                    .is_some_and(|expression| {
                        expression.contains("body_head") && expression.contains("slice(0,160)")
                    })
        })
    }));
    assert_eq!(client.transport_mut().incoming.len(), 0);
    assert!(!client.transport_mut().outgoing.iter().any(|frame| {
        serde_json::from_str::<Value>(frame).is_ok_and(|frame| {
            frame["method"] == "Page.navigate"
                && frame["params"]["url"] == "https://x.com/i/web/status/1"
        })
    }));
}

#[test]
fn fetch_url_stops_after_finished_timeline_json_while_other_api_calls_remain_pending() {
    let root = json!({"globalObjects":{"tweets":{"1":{"id_str":"1","full_text":"Timeline body","user_id_str":"u1","conversation_id_str":"1"}},"users":{"u1":{"name":"Timeline Author"}}}});
    let mut client = capture_client_for_core(
        200,
        root,
        "https://api.x.com/i/api/2/timeline/conversation/1.json?cursor=private",
    );
    let started = Instant::now();
    let document = fetch_url(
        &mut client,
        "https://x.com/a/status/1",
        FetchOptions {
            max_scrolls: 0,
            timeout_secs: 2,
            quiet_ms: 1,
        },
    )
    .unwrap();
    assert_eq!(document.text, "Timeline body");
    assert_eq!(document.author, "Timeline Author");
    assert!(started.elapsed() < std::time::Duration::from_millis(500));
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
                timeout_secs: 1,
                quiet_ms: 1,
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
            quiet_ms: 1,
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
fn fetch_url_expands_ssr_quote_article_once_and_merges_its_assets() {
    let mut client = CdpClient::new(SsrQuotePipe::default());
    let document = fetch_url(
        &mut client,
        "https://x.com/example_author/status/1",
        FetchOptions {
            max_scrolls: 0,
            timeout_secs: 2,
            quiet_ms: 1,
        },
    )
    .unwrap();

    let quote = document.quote.as_ref().unwrap();
    assert_eq!(quote.url.as_deref(), Some("https://x.com/i/article/2"));
    assert_eq!(quote.text.as_deref(), Some("Complete quoted article body"));
    assert_eq!(quote.state, AspectState::Complete);
    assert_eq!(document.media.len(), 3);
    assert!(document
        .media
        .iter()
        .any(|media| media.url.contains("outer.jpg")));
    assert!(document
        .media
        .iter()
        .any(|media| media.url.contains("quote-cover.jpg")));
    assert!(document
        .media
        .iter()
        .any(|media| media.url.contains("quote-body.jpg")));
    assert!(document
        .links
        .iter()
        .any(|link| link.url == "https://quoted.example/article"));
    assert_eq!(
        document
            .links
            .iter()
            .filter(|link| link.url == "https://quoted.example/article")
            .count(),
        1
    );
    assert_eq!(document.aspect_status.links, AspectState::Complete);
    assert_eq!(
        client.transport_mut().navigations,
        [
            "https://x.com/example_author/status/1",
            "https://x.com/i/article/2"
        ]
    );
    assert_eq!(
        client.transport_mut().body_requests,
        ["outer-request", "quote-request"]
    );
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
                timeout_secs: 1,
                quiet_ms: 1,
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
            quiet_ms: 1,
        },
    )
    .unwrap();
    assert_eq!(document.text, "DOM fallback fixture");
    assert!(document
        .missing_reasons
        .contains(&"thread_limit_reached".into()));
}

#[test]
fn fetch_url_waits_for_api_quiet_window_after_finished_request() {
    let tweet = json!({"tweet":{"rest_id":"1","legacy":{"full_text":"quiet-window body","entities":{"urls":[]},"extended_entities":{"media":[]}}}});
    let mut client = capture_client(200, tweet);
    let started = Instant::now();
    let document = fetch_url(
        &mut client,
        "https://x.com/a/status/1",
        FetchOptions {
            max_scrolls: 0,
            timeout_secs: 2,
            quiet_ms: 60,
        },
    )
    .unwrap();
    assert_eq!(document.text, "quiet-window body");
    assert!(started.elapsed() >= std::time::Duration::from_millis(50));
}

#[test]
fn fetch_url_without_x_api_waits_to_deadline_but_error_dom_stops_early() {
    let mut no_api = CdpClient::new(Fake::new(json!({}), vec![], None));
    let started = Instant::now();
    assert!(matches!(
        fetch_url(
            &mut no_api,
            "https://x.com/a/status/1",
            FetchOptions {
                max_scrolls: 0,
                timeout_secs: 1,
                quiet_ms: 1,
            },
        ),
        Err(XError::Failed)
    ));
    assert!(started.elapsed() >= std::time::Duration::from_millis(900));

    let mut error_page = CdpClient::new(Fake::new(json!({"error":true}), vec![], None));
    let started = Instant::now();
    assert_eq!(
        fetch_url(
            &mut error_page,
            "https://x.com/a/status/1",
            FetchOptions {
                max_scrolls: 0,
                timeout_secs: 2,
                quiet_ms: 1,
            },
        )
        .unwrap_err(),
        XError::ChallengeDetected
    );
    assert!(started.elapsed() < std::time::Duration::from_millis(500));
}

#[test]
fn chrome_error_page_and_navigate_error_text_fail_fast() {
    let mut chrome_error = CdpClient::new(Fake::new(
        json!({"url":"chrome-error://chromewebdata/?auth_token=private"}),
        vec![],
        None,
    ));
    let started = Instant::now();
    assert!(matches!(
        fetch_url(
            &mut chrome_error,
            "https://x.com/a/status/1",
            FetchOptions {
                max_scrolls: 0,
                timeout_secs: 30,
                ..FetchOptions::default()
            }
        ),
        Err(XError::Cdp(message)) if message.contains("page_load_failed: chrome-error://chromewebdata/")
            && !message.contains("private")
    ));
    assert!(started.elapsed() < std::time::Duration::from_millis(500));

    let mut error_text = CdpClient::new(Fake::new(json!({}), vec![], None));
    error_text.transport_mut().navigation_error =
        Some("net::ERR_HTTP_RESPONSE_CODE_FAILURE".into());
    assert!(matches!(
        fetch_url(
            &mut error_text,
            "https://x.com/a/status/1",
            FetchOptions::default()
        ),
        Err(XError::Cdp(message)) if message == "page_load_failed: net::ERR_HTTP_RESPONSE_CODE_FAILURE"
    ));
}

struct Fake {
    incoming: VecDeque<String>,
    outgoing: Vec<String>,
    dom: Value,
    body: Option<Value>,
    status: Option<u16>,
    navigation_error: Option<String>,
    navigate_count: usize,
}

#[derive(Default)]
struct QuotePipe {
    incoming: VecDeque<String>,
    navigations: usize,
}

#[derive(Default)]
struct SsrQuotePipe {
    incoming: VecDeque<String>,
    navigations: Vec<String>,
    body_requests: Vec<String>,
}

impl SsrQuotePipe {
    fn main_dom() -> Value {
        json!({
            "url":"https://x.com/example_author/status/1",
            "title":"X 上的 Example Author：Outer commentary / X",
            "author":"Example Author",
            "text":"Outer commentary",
            "quote":{"id":"2","url":"https://x.com/i/article/2","text":"Quoted article preview","has_article_or_more":true},
            "media":[{"url":"https://pbs.twimg.com/media/outer.jpg?format=jpg&name=orig","alt":"Outer image","kind":"image"}],
            "links":[{"url":"https://quoted.example/article","display_url":"quoted.example/article"}],"thread":[],"thread_has_more":false
        })
    }

    fn quote_dom() -> Value {
        json!({
            "url":"https://x.com/i/article/2",
            "title":"Quoted article",
            "text":"Complete quoted article body",
            "article":true,
            "blocks":[{"kind":"p","text":"Complete quoted article body"}],
            "media":[
                {"url":"https://pbs.twimg.com/media/quote-cover.jpg?format=jpg&name=small","alt":"Quoted cover","kind":"image"},
                {"url":"https://pbs.twimg.com/media/quote-body.jpg?format=jpg&name=large","alt":"Quoted illustration","kind":"image"},
                {"url":"https://pbs.twimg.com/media/outer.jpg?format=jpg&name=small","alt":"Duplicate outer image","kind":"image"}
            ],
            "links":[{"url":"https://quoted.example/article","display_url":"quoted.example/article"}],
            "thread":[],"thread_has_more":false
        })
    }
}

impl CdpTransport for SsrQuotePipe {
    fn send_frame(&mut self, frame: &str) -> Result<(), CdpError> {
        let request: Value = serde_json::from_str(frame).unwrap();
        let id = request["id"].as_u64().unwrap();
        let method = request["method"].as_str().unwrap();
        let response = match method {
            "Page.navigate" => {
                let url = request["params"]["url"].as_str().unwrap().to_owned();
                self.navigations.push(url);
                let loader = if self.navigations.len() == 1 {
                    "outer-loader"
                } else {
                    "quote-loader"
                };
                self.incoming.push_back(
                    json!({"id":id,"result":{"loaderId":loader,"frameId":"main-frame"}})
                        .to_string(),
                );
                let (request_id, api_url) = if self.navigations.len() == 1 {
                    (
                        "outer-request",
                        "https://x.com/i/api/graphql/hash/TweetDetail?variables=%7B%7D",
                    )
                } else {
                    ("quote-request", "https://x.com/i/api/graphql/hash/ArticleEntityResultByRestId?variables=%7B%7D")
                };
                for event in [
                    json!({"method":"Network.requestWillBeSent","params":{"requestId":request_id,"loaderId":loader,"request":{"url":api_url}}}),
                    json!({"method":"Network.responseReceived","params":{"requestId":request_id,"loaderId":loader,"response":{"status":200}}}),
                    json!({"method":"Network.loadingFinished","params":{"requestId":request_id,"loaderId":loader}}),
                ] {
                    self.incoming.push_back(event.to_string());
                }
                return Ok(());
            }
            "Network.getResponseBody" => {
                let request_id = request["params"]["requestId"].as_str().unwrap();
                self.body_requests.push(request_id.to_owned());
                let body = if request_id == "outer-request" {
                    json!({"tweet":{"rest_id":"1","legacy":{"full_text":"Outer commentary","entities":{"urls":[]},"extended_entities":{"media":[]}}}})
                } else {
                    json!({"article":{"media":[]}})
                };
                json!({"id":id,"result":{"body":body.to_string()}})
            }
            "Runtime.evaluate" => {
                let dom = if self.navigations.len() == 1 {
                    Self::main_dom()
                } else {
                    Self::quote_dom()
                };
                json!({"id":id,"result":{"result":{"value":dom.to_string()}}})
            }
            _ => json!({"id":id,"result":{}}),
        };
        self.incoming.push_back(response.to_string());
        Ok(())
    }

    fn recv_frame(&mut self, _: Instant) -> Result<String, CdpError> {
        self.incoming.pop_front().ok_or(CdpError::Timeout)
    }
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
                    json!({"method":"Network.requestWillBeSent","params":{"requestId":"lost-quote-body","loaderId":"quote-loader","request":{"url":"https://api.x.com/graphql/options"}}}),
                    json!({"method":"Network.responseReceived","params":{"requestId":"lost-quote-body","loaderId":"quote-loader","response":{"status":204}}}),
                    json!({"method":"Network.loadingFinished","params":{"requestId":"lost-quote-body","loaderId":"quote-loader"}}),
                    json!({"method":"Network.requestWillBeSent","params":{"requestId":"q","loaderId":"quote-loader","request":{"url":"https://x.com/i/api/graphql/q/TweetResultByRestId"}}}),
                    json!({"method":"Network.responseReceived","params":{"requestId":"q","loaderId":"quote-loader","response":{"status":200}}}),
                    json!({"method":"Network.loadingFinished","params":{"requestId":"q","loaderId":"quote-loader"}}),
                ] {
                    self.incoming.push_back(event.to_string());
                }
            }
            "Network.getResponseBody" => {
                if req["params"]["requestId"] == "lost-quote-body" {
                    self.incoming.push_back(json!({"id":id,"error":{"code":-32000,"message":"No resource with given identifier found"}}).to_string());
                    return Ok(());
                }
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
            navigation_error: None,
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
            "Page.navigate" if self.navigation_error.is_some() => json!({
                "id":id,
                "result":{"errorText":self.navigation_error.as_deref().unwrap()}
            }),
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
