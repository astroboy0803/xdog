use crate::cdp::{CdpClient, CdpTransport};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetKind {
    Status,
    Article,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct XTarget {
    pub kind: TargetKind,
    pub id: String,
    pub canonical_url: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FetchOptions {
    pub max_scrolls: u32,
    pub timeout_secs: u64,
}
impl Default for FetchOptions {
    fn default() -> Self {
        Self {
            max_scrolls: 50,
            timeout_secs: 30,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Completeness {
    Full,
    Partial,
    Failed,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AspectState {
    Complete,
    Partial,
    Unavailable,
    NotApplicable,
    UnsupportedLayout,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AspectStatus {
    pub text: AspectState,
    pub note_tweet: AspectState,
    pub article: AspectState,
    pub quote: AspectState,
    pub thread: AspectState,
    pub media: AspectState,
    pub links: AspectState,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MediaItem {
    pub id: Option<String>,
    pub kind: String,
    pub url: String,
    pub alt_text: Option<String>,
    pub unmatched: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LinkItem {
    pub url: String,
    pub display_url: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QuoteItem {
    pub url: Option<String>,
    pub text: Option<String>,
    pub state: AspectState,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ThreadItem {
    pub id: String,
    pub author_id: String,
    pub conversation_id: String,
    pub text: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArticleBlock {
    pub kind: String,
    pub text: String,
    pub media_id: Option<String>,
    pub url: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct XDocument {
    pub source_url: String,
    pub canonical_url: String,
    pub title: String,
    pub captured_at: String,
    pub author: String,
    pub text: String,
    pub links: Vec<LinkItem>,
    pub media: Vec<MediaItem>,
    pub unmatched_media: Vec<MediaItem>,
    pub quote: Option<QuoteItem>,
    pub thread: Vec<ThreadItem>,
    pub article_blocks: Vec<ArticleBlock>,
    pub completeness: Completeness,
    pub aspect_status: AspectStatus,
    pub missing_reasons: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XError {
    InvalidUrl,
    InvalidOption,
    AuthRequired,
    ChallengeDetected,
    RateLimited,
    Cdp(String),
    Failed,
}
impl std::fmt::Display for XError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for XError {}

pub fn normalize_url(input: &str) -> Result<XTarget, XError> {
    let raw = input.trim();
    let full = if raw.contains("://") {
        raw.to_owned()
    } else {
        format!("https://{raw}")
    };
    let (scheme, rest) = full.split_once("://").ok_or(XError::InvalidUrl)?;
    if !scheme.eq_ignore_ascii_case("https") {
        return Err(XError::InvalidUrl);
    }
    let split = rest.find(['?', '#', '/']).unwrap_or(rest.len());
    let host = rest[..split].to_ascii_lowercase();
    if ![
        "x.com",
        "www.x.com",
        "mobile.x.com",
        "twitter.com",
        "www.twitter.com",
        "mobile.twitter.com",
    ]
    .contains(&host.as_str())
        || host.contains('@')
        || host.contains(':')
    {
        return Err(XError::InvalidUrl);
    }
    let tail = &rest[split..];
    let path = tail.split(['?', '#']).next().unwrap_or("");
    let parts: Vec<_> = path.split('/').filter(|x| !x.is_empty()).collect();
    let (kind, id) = if parts.len() == 3 && parts[0] == "i" && parts[1] == "article" {
        (TargetKind::Article, parts[2])
    } else if parts.len() == 3 && parts[1] == "status" {
        (TargetKind::Status, parts[2])
    } else if parts.len() == 4 && parts[0] == "i" && parts[1] == "web" && parts[2] == "status" {
        (TargetKind::Status, parts[3])
    } else {
        return Err(XError::InvalidUrl);
    };
    if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(XError::InvalidUrl);
    }
    let canonical_url = match kind {
        TargetKind::Status => format!("https://x.com/i/web/status/{id}"),
        TargetKind::Article => format!("https://x.com/i/article/{id}"),
    };
    Ok(XTarget {
        kind,
        id: id.into(),
        canonical_url,
    })
}

#[derive(Default, Debug)]
pub struct RequestLedger {
    pub loader_id: Option<String>,
    pub request_urls: HashMap<String, String>,
    pub response_status: HashMap<String, u16>,
    pub finished: BTreeSet<String>,
    pub failed: BTreeSet<String>,
    pub bodies: BTreeMap<String, Value>,
}
impl RequestLedger {
    pub fn for_loader(loader_id: Option<String>) -> Self {
        Self {
            loader_id,
            ..Self::default()
        }
    }
    pub fn on_event(&mut self, event: &Value) {
        let p = &event["params"];
        if let (Some(expected), Some(actual)) = (self.loader_id.as_deref(), p["loaderId"].as_str())
        {
            if expected != actual {
                return;
            }
        }
        if let Some(m) = event["method"].as_str() {
            match m {
                "Network.requestWillBeSent" => {
                    if let (Some(id), Some(url)) =
                        (p["requestId"].as_str(), p["request"]["url"].as_str())
                    {
                        self.request_urls.insert(id.into(), url.into());
                    }
                }
                "Network.responseReceived" => {
                    if let (Some(id), Some(status)) =
                        (p["requestId"].as_str(), p["response"]["status"].as_u64())
                    {
                        self.response_status.insert(id.into(), status as u16);
                    }
                }
                "Network.loadingFinished" => {
                    if let Some(id) = p["requestId"].as_str() {
                        self.finished.insert(id.into());
                    }
                }
                "Network.loadingFailed" => {
                    if let Some(id) = p["requestId"].as_str() {
                        self.failed.insert(id.into());
                    }
                }
                _ => {}
            }
        }
    }
    pub fn is_x_api_url(url: &str) -> bool {
        url.contains("/graphql/") || url.contains("/i/api/")
    }
}

fn command<T: CdpTransport>(
    c: &mut CdpClient<T>,
    method: &str,
    params: Value,
    secs: u64,
) -> Result<Value, XError> {
    c.call(method, params, None, Duration::from_secs(secs))
        .map_err(|e| XError::Cdp(redact(&e.to_string())))
}
fn redact(input: &str) -> String {
    let mut s = input.to_owned();
    for key in ["auth_token", "ct0", "Cookie", "Authorization"] {
        let mut start_at = 0;
        while let Some(i) = s[start_at..]
            .to_ascii_lowercase()
            .find(&key.to_ascii_lowercase())
            .map(|n| n + start_at)
        {
            let end = if key.eq_ignore_ascii_case("cookie")
                || key.eq_ignore_ascii_case("authorization")
            {
                s[i..]
                    .find(['\n', '\r', ',', '}'])
                    .map(|n| i + n)
                    .unwrap_or(s.len())
            } else {
                s[i..]
                    .find([' ', '\t', ',', ';', '\n', '\r', '&', '}'])
                    .map(|n| i + n)
                    .unwrap_or(s.len())
            };
            s.replace_range(i..end, "[redacted]");
            start_at = i + 10;
            if start_at >= s.len() {
                break;
            }
        }
    }
    s
}
pub fn fetch_url<T: CdpTransport>(
    client: &mut CdpClient<T>,
    url: &str,
    options: FetchOptions,
) -> Result<XDocument, XError> {
    let target = normalize_url(url)?;
    if options.max_scrolls > 100 {
        return Err(XError::InvalidOption);
    }
    let secs = options.timeout_secs.max(1);
    command(client, "Page.enable", json!({}), secs)?;
    command(client, "Network.enable", json!({}), secs)?;
    let navigation = command(
        client,
        "Page.navigate",
        json!({"url":target.canonical_url}),
        secs,
    )?;
    let mut ledger = RequestLedger::for_loader(navigation["loaderId"].as_str().map(str::to_owned));
    let deadline = Instant::now() + Duration::from_secs(secs.min(10));
    let mut last_api_activity = Instant::now();
    let mut seen_api = false;
    loop {
        if Instant::now() >= deadline {
            break;
        }
        let events = client
            .poll_events(Duration::from_millis(100))
            .map_err(|e| XError::Cdp(redact(&e.to_string())))?;
        for e in &events {
            let method = e["method"].as_str().unwrap_or("");
            if method == "Network.requestWillBeSent"
                && e.pointer("/params/request/url")
                    .and_then(Value::as_str)
                    .is_some_and(RequestLedger::is_x_api_url)
            {
                seen_api = true;
                last_api_activity = Instant::now();
            }
            let request_id = e
                .pointer("/params/requestId")
                .and_then(Value::as_str)
                .unwrap_or("");
            if RequestLedger::is_x_api_url(
                ledger
                    .request_urls
                    .get(request_id)
                    .map(String::as_str)
                    .unwrap_or(""),
            ) {
                last_api_activity = Instant::now();
            }
            ledger.on_event(e);
            if method == "Network.responseReceived" && e["params"]["response"]["status"] == 429 {
                return Err(XError::RateLimited);
            }
        }
        let inflight = ledger.request_urls.iter().any(|(id, url)| {
            RequestLedger::is_x_api_url(url)
                && !ledger.finished.contains(id)
                && !ledger.failed.contains(id)
        });
        if !inflight
            && Instant::now().duration_since(last_api_activity) >= Duration::from_millis(250)
        {
            break;
        }
        if !seen_api
            && Instant::now().duration_since(last_api_activity) >= Duration::from_millis(500)
        {
            break;
        }
    }
    if client.dropped_events() > 0 { /* reflected in completeness below */ }
    let mut roots = Vec::new();
    for id in ledger.finished.iter() {
        if let Some(url) = ledger.request_urls.get(id) {
            if RequestLedger::is_x_api_url(url) {
                let body = command(
                    client,
                    "Network.getResponseBody",
                    json!({"requestId":id}),
                    secs,
                )?;
                if let Some(text) = body["body"].as_str() {
                    if let Ok(v) = serde_json::from_str::<Value>(text) {
                        ledger.bodies.insert(id.clone(), v.clone());
                        roots.push(v)
                    }
                }
            }
        }
    }
    let expression = r#"(()=>{const a=document.querySelector('[data-testid="twitterArticleRichTextView"]');const t=document.querySelector('[data-testid="tweetText"]');const blocks=a?[...a.querySelectorAll('h1,h2,h3,p,li,pre,table,blockquote,[data-media-id]')].map(e=>({kind:e.tagName.toLowerCase(),text:e.innerText||'',media_id:e.getAttribute('data-media-id'),url:e.querySelector('a')?.href||null})):[];const tweets=[...document.querySelectorAll('[data-testid="tweet"]')].map(e=>({id:e.querySelector('a[href*="/status/"]')?.href?.match(/status\/(\d+)/)?.[1]||'',author:e.querySelector('[data-testid="User-Name"] a')?.getAttribute('href')||'',text:e.querySelector('[data-testid="tweetText"]')?.innerText||''}));const more=!!document.querySelector('[data-testid*="ShowMore"],[data-testid*="showMore"]');return JSON.stringify({title:document.title,text:a?.innerText||t?.innerText||'',article:!!a,blocks,thread:tweets,thread_has_more:more,html:a?.innerHTML||'',url:location.href,auth:!!document.querySelector('[data-testid="loginButton"]'),challenge:!!document.querySelector('iframe[src*=arkose], [data-testid*=captcha]'),warning:!!document.querySelector('[data-testid*="accountSuspended"],[data-testid*="accountLock"],[data-testid*="account-warning"]')})})()"#;
    let dom = command(
        client,
        "Runtime.evaluate",
        json!({"expression":expression,"returnByValue":true}),
        secs,
    )?;
    let domval = dom
        .pointer("/result/value")
        .and_then(Value::as_str)
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .unwrap_or_else(|| dom.get("dom").cloned().unwrap_or(Value::Null));
    if domval["auth"] == true {
        return Err(XError::AuthRequired);
    }
    if domval["challenge"] == true {
        return Err(XError::ChallengeDetected);
    }
    if domval["warning"] == true {
        return Err(XError::ChallengeDetected);
    }
    let mut root = roots
        .iter()
        .find(|r| find_tweet(r, &target.id).is_some())
        .cloned()
        .or_else(|| domval.get("fixture").cloned())
        .unwrap_or(Value::Null);
    let article_graph = roots
        .iter()
        .find_map(|r| r.get("article").cloned())
        .unwrap_or(Value::Null);
    let author_handle = target_author_handle(&roots, &target.id, url);
    let thread_more = capture_thread(
        client,
        &mut ledger,
        &mut roots,
        ThreadCapture {
            initial: &domval,
            max_scrolls: options.max_scrolls,
            secs,
            is_status: target.kind == TargetKind::Status,
            target_id: &target.id,
            target_handle: author_handle.as_deref(),
        },
    )?;
    if thread_more {
        root["thread_has_more"] = json!(true);
    }
    let article_media = root
        .get("article")
        .cloned()
        .filter(|v| !v.is_null())
        .unwrap_or(article_graph);
    let mut gathered = roots;
    if !gathered.contains(&root) {
        gathered.push(root);
    }
    root = json!({"thread_has_more":thread_more,"article":article_media,"results":gathered});
    let mut doc = parse_document(&target, url, &root, &domval, options.max_scrolls)?;
    if let Some((quote_url, quote_id)) =
        truncated_quote(&root, &target.id).filter(|(_, id)| id != &target.id)
    {
        if let Some(full) = fetch_quote_depth1(client, &quote_url, &quote_id, secs)? {
            if let Some(q) = doc.quote.as_mut() {
                q.text = Some(full);
                q.state = AspectState::Complete;
                doc.aspect_status.quote = AspectState::Complete;
            }
            doc.missing_reasons
                .retain(|r| r != "quoted_content_unavailable" && r != "quoted_content_truncated");
            if doc.missing_reasons.is_empty() {
                doc.completeness = Completeness::Full;
            }
        }
    }
    if client.dropped_events() > 0 {
        doc.completeness = Completeness::Partial;
        doc.missing_reasons.push("cdp_events_dropped".into());
    }
    Ok(doc)
}

fn runtime_value<T: CdpTransport>(
    client: &mut CdpClient<T>,
    expression: &str,
    secs: u64,
) -> Result<Value, XError> {
    let result = command(
        client,
        "Runtime.evaluate",
        json!({"expression":expression,"returnByValue":true}),
        secs,
    )?;
    Ok(result
        .pointer("/result/value")
        .and_then(Value::as_str)
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or(Value::Null))
}

struct ThreadCapture<'a> {
    initial: &'a Value,
    max_scrolls: u32,
    secs: u64,
    is_status: bool,
    target_id: &'a str,
    target_handle: Option<&'a str>,
}
fn capture_thread<T: CdpTransport>(
    client: &mut CdpClient<T>,
    ledger: &mut RequestLedger,
    roots: &mut Vec<Value>,
    capture: ThreadCapture<'_>,
) -> Result<bool, XError> {
    if !capture.is_status {
        return Ok(false);
    }
    let mut ids: BTreeSet<String> = capture.initial["thread"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| t["id"].as_str().map(str::to_owned))
        .collect();
    let mut stable = 0;
    if capture.max_scrolls == 0 {
        return Ok(true);
    }
    for index in 0..capture.max_scrolls {
        let direction = if index == 0 { -1 } else { 1 };
        let action = format!(
            r#"(()=>{{const b=document.querySelector('[data-testid*="tweet"] [aria-expanded="false"]');if(b)b.click();if({direction}<0)window.scrollTo(0,0);else window.scrollBy(0,window.innerHeight);return true}})()"#
        );
        command(
            client,
            "Runtime.evaluate",
            json!({"expression":action,"returnByValue":true}),
            capture.secs,
        )?;
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .subsec_nanos();
        std::thread::sleep(Duration::from_millis(40 + (nanos % 110) as u64));
        let events = client
            .poll_events(Duration::from_millis(250))
            .map_err(|e| XError::Cdp(redact(&e.to_string())))?;
        for event in events {
            if event["method"] == "Network.responseReceived"
                && event
                    .pointer("/params/response/status")
                    .and_then(Value::as_u64)
                    == Some(429)
            {
                return Err(XError::RateLimited);
            }
            ledger.on_event(&event);
        }
        let finished: Vec<_> = ledger
            .finished
            .iter()
            .filter(|id| !ledger.bodies.contains_key(*id))
            .cloned()
            .collect();
        for id in finished {
            if ledger
                .request_urls
                .get(&id)
                .is_some_and(|u| RequestLedger::is_x_api_url(u))
            {
                let body = command(
                    client,
                    "Network.getResponseBody",
                    json!({"requestId":id}),
                    capture.secs,
                )?;
                if let Some(raw) = body["body"].as_str() {
                    if let Ok(value) = serde_json::from_str::<Value>(raw) {
                        ledger.bodies.insert(id, value.clone());
                        roots.push(value);
                    }
                }
            }
        }
        let snapshot = runtime_value(
            client,
            r#"(()=>{const thread=[...document.querySelectorAll('[data-testid="tweet"]')].map(e=>({id:e.querySelector('a[href*="/status/"]')?.href?.match(/status\/(\d+)/)?.[1]||'',author:e.querySelector('[data-testid="User-Name"] a')?.getAttribute('href')||''}));return JSON.stringify({thread,thread_has_more:!!document.querySelector('[data-testid*="ShowMore"],[data-testid*="showMore"]')})})()"#,
            capture.secs,
        )?;
        let mut next: BTreeSet<String> = snapshot["thread"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| t["id"].as_str().map(str::to_owned))
            .collect();
        if next.difference(&ids).next().is_some() {
            stable = 0
        } else {
            stable += 1
        }
        ids.append(&mut next);
        if stable >= 2 {
            return Ok(false);
        }
        if direction > 0 {
            if let (Some(handle), Some(items)) =
                (capture.target_handle, snapshot["thread"].as_array())
            {
                if let Some(target_index) = items
                    .iter()
                    .position(|t| t["id"].as_str() == Some(capture.target_id))
                {
                    if items
                        .iter()
                        .skip(target_index + 1)
                        .find_map(|t| t["author"].as_str())
                        .is_some_and(|author| canonical_handle(author) != canonical_handle(handle))
                    {
                        return Ok(false);
                    }
                }
            }
        }
        if index + 1 == capture.max_scrolls {
            return Ok(true);
        }
    }
    Ok(false)
}

fn canonical_handle(path: &str) -> String {
    path.trim_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("")
        .trim_start_matches('@')
        .to_ascii_lowercase()
}
fn target_author_handle(roots: &[Value], id: &str, source: &str) -> Option<String> {
    if let Some(tweet) = roots.iter().find_map(|r| find_tweet(r, id)) {
        if let Some(handle) = tweet
            .pointer("/core/user_results/result/legacy/screen_name")
            .and_then(Value::as_str)
        {
            return Some(handle.to_owned());
        }
        if let Some(handle) = tweet
            .pointer("/legacy/user_screen_name")
            .and_then(Value::as_str)
        {
            return Some(handle.to_owned());
        }
    }
    let path = source.split("//").nth(1)?.split(['?', '#']).next()?;
    let parts: Vec<_> = path.split('/').filter(|x| !x.is_empty()).collect();
    parts
        .iter()
        .position(|p| *p == "status")
        .and_then(|i| i.checked_sub(1))
        .filter(|i| parts.get(*i).is_some_and(|p| *p != "i" && *p != "web"))
        .map(|i| parts[i].to_owned())
}

fn truncated_quote(root: &Value, target_id: &str) -> Option<(String, String)> {
    let tweet = find_tweet(root, target_id)?;
    let q = tweet.pointer("/quoted_status_result/result")?;
    let expandable = q
        .pointer("/legacy/note_tweet/note_tweet_results/result/is_expandable")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || q.pointer("/legacy/is_expandable")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        || q.get("article").is_some();
    if !expandable {
        return None;
    }
    let id = q["rest_id"]
        .as_str()
        .or_else(|| q.pointer("/legacy/id_str").and_then(Value::as_str))?;
    Some((format!("https://x.com/i/web/status/{id}"), id.to_owned()))
}
fn fetch_quote_depth1<T: CdpTransport>(
    client: &mut CdpClient<T>,
    url: &str,
    id: &str,
    secs: u64,
) -> Result<Option<String>, XError> {
    let navigation = command(client, "Page.navigate", json!({"url":url}), secs)?;
    let events = client
        .poll_events(Duration::from_millis(500))
        .map_err(|e| XError::Cdp(redact(&e.to_string())))?;
    let mut ledger = RequestLedger::for_loader(navigation["loaderId"].as_str().map(str::to_owned));
    for event in events {
        ledger.on_event(&event);
        if event["method"] == "Network.responseReceived"
            && event
                .pointer("/params/response/status")
                .and_then(Value::as_u64)
                == Some(429)
        {
            return Err(XError::RateLimited);
        }
    }
    let state = runtime_value(
        client,
        r#"(()=>JSON.stringify({auth:!!document.querySelector('[data-testid="loginButton"]'),challenge:!!document.querySelector('iframe[src*=arkose],[data-testid*=captcha]'),warning:!!document.querySelector('[data-testid*="accountSuspended"],[data-testid*="accountLock"]')}))()"#,
        secs,
    )?;
    if state["auth"] == true {
        return Err(XError::AuthRequired);
    }
    if state["challenge"] == true || state["warning"] == true {
        return Err(XError::ChallengeDetected);
    }
    for request_id in ledger.finished.iter() {
        if ledger
            .request_urls
            .get(request_id)
            .is_some_and(|u| RequestLedger::is_x_api_url(u))
        {
            let body = command(
                client,
                "Network.getResponseBody",
                json!({"requestId":request_id}),
                secs,
            )?;
            if let Some(text) = body["body"].as_str() {
                if let Ok(value) = serde_json::from_str::<Value>(text) {
                    if let Some(tweet) = find_tweet(&value, id) {
                        let t = tweet
                            .pointer("/legacy/note_tweet/note_tweet_results/result/text")
                            .and_then(Value::as_str)
                            .or_else(|| tweet.pointer("/legacy/full_text").and_then(Value::as_str));
                        if let Some(t) = t {
                            return Ok(Some(t.into()));
                        }
                    }
                }
            }
        }
    }
    Ok(None)
}

fn parse_document(
    target: &XTarget,
    source: &str,
    root: &Value,
    dom: &Value,
    max_scrolls: u32,
) -> Result<XDocument, XError> {
    let tweet = find_tweet(root, target.id.as_str())
        .or_else(|| root.get("tweet").filter(|v| !v.is_null()).cloned());
    let legacy = tweet.as_ref().and_then(|v| v.get("legacy")).unwrap_or(root);
    let note_text = legacy
        .pointer("/note_tweet/note_tweet_results/result/text")
        .and_then(Value::as_str);
    let note_expandable = legacy
        .pointer("/note_tweet/note_tweet_results/result/is_expandable")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || legacy
            .pointer("/is_expandable")
            .and_then(Value::as_bool)
            .unwrap_or(false);
    let note_missing = note_expandable && note_text.is_none();
    let mut missing = Vec::new();
    if target.kind == TargetKind::Status && tweet.is_none() {
        missing.push("graphql_data_unavailable".into());
    }
    if note_missing {
        missing.push("note_tweet_truncated".into());
    }
    let text = note_text
        .or_else(|| legacy["full_text"].as_str())
        .or_else(|| dom["text"].as_str())
        .unwrap_or("")
        .to_owned();
    let author = legacy
        .pointer("/user/name")
        .or_else(|| {
            tweet
                .as_ref()
                .and_then(|v| v.pointer("/core/user_results/result/legacy/name"))
        })
        .and_then(Value::as_str)
        .unwrap_or("Unknown author")
        .to_owned();
    let title = dom["title"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{}: {}", author, text.chars().take(80).collect::<String>()));
    let mut links = Vec::new();
    if let Some(urls) = legacy.pointer("/entities/urls").and_then(Value::as_array) {
        for u in urls {
            if let Some(url) = u["expanded_url"].as_str() {
                links.push(LinkItem {
                    url: url.into(),
                    display_url: u["display_url"].as_str().map(str::to_owned),
                });
            }
        }
    }
    let mut media = Vec::new();
    let mut media_missing = false;
    let arr = legacy
        .pointer("/extended_entities/media")
        .and_then(Value::as_array)
        .or_else(|| legacy.pointer("/entities/media").and_then(Value::as_array));
    if let Some(items) = arr {
        for m in items {
            let kind = m["type"].as_str().unwrap_or("image");
            let best = if kind == "video" || kind == "animated_gif" {
                m.pointer("/video_info/variants")
                    .and_then(Value::as_array)
                    .and_then(|vs| {
                        vs.iter()
                            .filter(|v| {
                                v["content_type"] == "video/mp4"
                                    && v["url"].as_str().is_some_and(|u| !u.starts_with("blob:"))
                            })
                            .max_by_key(|v| v["bitrate"].as_u64().unwrap_or(0))
                    })
                    .and_then(|v| v["url"].as_str())
            } else {
                m["media_url_https"].as_str()
            };
            if let Some(u) = best.filter(|u| !u.starts_with("blob:")) {
                media.push(MediaItem {
                    id: m["id_str"].as_str().map(str::to_owned),
                    kind: kind.into(),
                    url: u.into(),
                    alt_text: m["ext_alt_text"].as_str().map(str::to_owned),
                    unmatched: false,
                });
            } else {
                media_missing = true;
            }
        }
    }
    let mut quote = None;
    let mut aspect_quote = AspectState::NotApplicable;
    if let Some(q) = tweet
        .as_ref()
        .and_then(|v| v.pointer("/quoted_status_result/result"))
    {
        let ql = &q["legacy"];
        let qurl = format!(
            "https://x.com/i/web/status/{}",
            q["rest_id"]
                .as_str()
                .or_else(|| ql["id_str"].as_str())
                .unwrap_or("unknown")
        );
        let truncated = q
            .pointer("/legacy/note_tweet/note_tweet_results/result/is_expandable")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || q.pointer("/legacy/is_expandable")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            || q.get("article").is_some();
        if q.get("__typename").and_then(Value::as_str) == Some("TweetTombstone") || ql.is_null() {
            quote = Some(QuoteItem {
                url: Some(qurl),
                text: None,
                state: AspectState::Unavailable,
            });
            aspect_quote = AspectState::Unavailable;
            missing.push("quoted_content_unavailable".into())
        } else if truncated {
            quote = Some(QuoteItem {
                url: Some(qurl),
                text: ql["full_text"].as_str().map(str::to_owned),
                state: AspectState::Partial,
            });
            aspect_quote = AspectState::Partial;
            missing.push("quoted_content_truncated".into());
        } else {
            quote = Some(QuoteItem {
                url: Some(qurl),
                text: ql["full_text"].as_str().map(str::to_owned),
                state: AspectState::Complete,
            });
            aspect_quote = AspectState::Complete;
        }
    }
    let article = target.kind == TargetKind::Article;
    let mut blocks = Vec::new();
    let mut unmatched = Vec::new();
    let mut article_state = AspectState::NotApplicable;
    let mut media_state = if media_missing {
        AspectState::Partial
    } else if media.is_empty() {
        AspectState::NotApplicable
    } else {
        AspectState::Complete
    };
    if article {
        article_state = if dom["article"] == true {
            AspectState::Complete
        } else {
            AspectState::UnsupportedLayout
        };
        if article_state == AspectState::UnsupportedLayout {
            missing.push("unsupported_layout".into());
        }
        if let Some(a) = dom["blocks"].as_array() {
            for b in a {
                let block_url = b["url"]
                    .as_str()
                    .filter(|u| !u.starts_with("blob:"))
                    .map(str::to_owned);
                if b["url"].as_str().is_some_and(|u| u.starts_with("blob:")) {
                    media_missing = true;
                }
                blocks.push(ArticleBlock {
                    kind: b["kind"].as_str().unwrap_or("text").into(),
                    text: b["text"].as_str().unwrap_or("").into(),
                    media_id: b["media_id"].as_str().map(str::to_owned),
                    url: block_url,
                });
            }
        }
        if let Some(gm) = root.pointer("/article/media").and_then(Value::as_array) {
            let ids: BTreeSet<_> = blocks
                .iter()
                .filter_map(|b| b.media_id.as_deref())
                .collect();
            for m in gm {
                let id = m["id"].as_str();
                let url = m["url"].as_str().unwrap_or("");
                let item = MediaItem {
                    id: id.map(str::to_owned),
                    kind: m["kind"].as_str().unwrap_or("image").into(),
                    url: url.into(),
                    alt_text: m["alt_text"].as_str().map(str::to_owned),
                    unmatched: id.is_none_or(|i| !ids.contains(i)),
                };
                if item.url.starts_with("blob:") {
                    media_missing = true;
                    continue;
                }
                if item.unmatched {
                    unmatched.push(item)
                } else {
                    media.push(item)
                }
            }
        }
        if !unmatched.is_empty() || media_missing {
            media_state = AspectState::Partial;
            if !unmatched.is_empty() {
                missing.push("unmatched_media".into());
            }
            if media_missing {
                missing.push("media_url_unavailable".into());
            }
        }
    }
    if media_missing && !article {
        missing.push("media_url_unavailable".into());
    }
    let thread = thread_items(root, &author, &target.id);
    let thread_partial = root["thread_has_more"] == true && max_scrolls <= 100;
    if thread_partial {
        missing.push("thread_limit_reached".into());
    }
    let thread_applicable = root["thread_has_more"] == true
        || legacy["in_reply_to_status_id_str"].as_str().is_some()
        || legacy["conversation_id_str"]
            .as_str()
            .is_some_and(|id| id != target.id)
        || thread.len() > 1;
    let thread_missing = thread_applicable && thread.is_empty();
    let thread_empty = thread.is_empty();
    if thread_missing {
        missing.push("thread_content_unavailable".into());
    }
    if text.is_empty() {
        return Err(XError::Failed);
    }
    let completeness = if missing.is_empty() {
        Completeness::Full
    } else {
        Completeness::Partial
    };
    let captured_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .to_string();
    Ok(XDocument {
        source_url: source.into(),
        canonical_url: target.canonical_url.clone(),
        title,
        captured_at,
        author,
        text,
        links,
        media,
        unmatched_media: unmatched,
        quote,
        thread,
        article_blocks: blocks,
        completeness,
        aspect_status: AspectStatus {
            text: if target.kind == TargetKind::Status && tweet.is_none() {
                AspectState::Partial
            } else {
                AspectState::Complete
            },
            note_tweet: if legacy["note_tweet"].is_null() {
                AspectState::NotApplicable
            } else if note_missing {
                AspectState::Partial
            } else {
                AspectState::Complete
            },
            article: article_state,
            quote: aspect_quote,
            thread: if thread_partial || thread_missing {
                AspectState::Partial
            } else if thread_empty {
                AspectState::NotApplicable
            } else {
                AspectState::Complete
            },
            media: media_state,
            links: if links_empty(root) {
                AspectState::NotApplicable
            } else {
                AspectState::Complete
            },
        },
        missing_reasons: missing,
    })
}
fn links_empty(v: &Value) -> bool {
    v.pointer("/legacy/entities/urls")
        .and_then(Value::as_array)
        .is_none_or(|a| a.is_empty())
}
fn thread_items(root: &Value, author: &str, target_id: &str) -> Vec<ThreadItem> {
    if let Some(items) = root.get("thread").and_then(Value::as_array) {
        let mut v = Vec::new();
        for t in items {
            if t["author"] == author {
                v.push(ThreadItem {
                    id: t["id"].as_str().unwrap_or("").into(),
                    author_id: t["author_id"].as_str().unwrap_or("").into(),
                    conversation_id: t["conversation_id"].as_str().unwrap_or("").into(),
                    text: t["text"].as_str().unwrap_or("").into(),
                });
            }
        }
        return v;
    }
    let Some(target) = find_tweet(root, target_id) else {
        return Vec::new();
    };
    let target_legacy = &target["legacy"];
    let author_id = target
        .pointer("/core/user_results/result/rest_id")
        .and_then(Value::as_str)
        .or_else(|| target_legacy["user_id_str"].as_str())
        .unwrap_or("");
    let conversation = target_legacy["conversation_id_str"]
        .as_str()
        .unwrap_or(target_id);
    if author_id.is_empty() {
        return Vec::new();
    }
    let mut candidates = HashMap::<String, (ThreadItem, Option<String>)>::new();
    collect_thread_candidates(root, author_id, conversation, &mut candidates);
    let Some((_, target_parent)) = candidates.get(target_id) else {
        return Vec::new();
    };
    let mut before = Vec::new();
    let mut cursor = target_parent.clone();
    let mut visited = BTreeSet::new();
    while let Some(parent) = cursor {
        if parent == target_id {
            break;
        }
        if !visited.insert(parent.clone()) {
            break;
        }
        let Some((item, next)) = candidates.get(&parent) else {
            break;
        };
        before.push(item.clone());
        cursor = next.clone();
    }
    before.reverse();
    let mut result = before;
    if let Some((item, _)) = candidates.get(target_id) {
        result.push(item.clone());
    }
    let mut cursor = target_id.to_owned();
    loop {
        let next = candidates
            .iter()
            .find(|(id, (_, parent))| {
                !result.iter().any(|x| &x.id == *id) && parent.as_deref() == Some(cursor.as_str())
            })
            .map(|(id, (item, _))| (id.clone(), item.clone()));
        let Some((id, item)) = next else { break };
        cursor = id;
        result.push(item);
    }
    result
}
fn collect_thread_candidates(
    root: &Value,
    author_id: &str,
    conversation: &str,
    out: &mut HashMap<String, (ThreadItem, Option<String>)>,
) {
    if root.is_object() {
        if let Some(legacy) = root.get("legacy") {
            let id = root["rest_id"]
                .as_str()
                .or_else(|| legacy["id_str"].as_str())
                .unwrap_or("");
            let user = root
                .pointer("/core/user_results/result/rest_id")
                .and_then(Value::as_str)
                .or_else(|| legacy["user_id_str"].as_str())
                .unwrap_or("");
            let conv = legacy["conversation_id_str"].as_str().unwrap_or("");
            if !id.is_empty() && user == author_id && conv == conversation {
                out.insert(
                    id.into(),
                    (
                        ThreadItem {
                            id: id.into(),
                            author_id: user.into(),
                            conversation_id: conv.into(),
                            text: legacy["note_tweet"]["note_tweet_results"]["result"]["text"]
                                .as_str()
                                .or_else(|| legacy["full_text"].as_str())
                                .unwrap_or("")
                                .into(),
                        },
                        legacy["in_reply_to_status_id_str"]
                            .as_str()
                            .map(str::to_owned),
                    ),
                );
            }
        }
        for value in root.as_object().into_iter().flat_map(|m| m.values()) {
            collect_thread_candidates(value, author_id, conversation, out);
        }
    } else if let Some(array) = root.as_array() {
        for value in array {
            collect_thread_candidates(value, author_id, conversation, out);
        }
    }
}
fn find_tweet(root: &Value, id: &str) -> Option<Value> {
    if root.is_object() {
        if (root["rest_id"].as_str() == Some(id) || root["id_str"].as_str() == Some(id))
            && root.get("legacy").is_some()
        {
            return Some(root.clone());
        }
        for (_, v) in root.as_object()? {
            if let Some(found) = find_tweet(v, id) {
                return Some(found);
            }
        }
    } else if let Some(a) = root.as_array() {
        for v in a {
            if let Some(found) = find_tweet(v, id) {
                return Some(found);
            }
        }
    }
    None
}

#[cfg(test)]
mod test;
