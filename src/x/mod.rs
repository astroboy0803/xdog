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
    pub quiet_ms: u64,
}
impl Default for FetchOptions {
    fn default() -> Self {
        Self {
            max_scrolls: 50,
            timeout_secs: 30,
            quiet_ms: 900,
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
        TargetKind::Status if parts.len() == 4 => format!("https://x.com/i/web/status/{id}"),
        TargetKind::Status => format!("https://x.com/{}/status/{id}", parts[0]),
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
    body_attempted: BTreeSet<String>,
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
    pub fn on_main_frame_navigated(&mut self, event: &Value, main_frame_id: Option<&str>) {
        if event["method"] != "Page.frameNavigated" {
            return;
        }
        let frame = &event["params"]["frame"];
        let frame_id = frame["id"].as_str();
        let is_main_frame =
            frame_id.is_some_and(|id| main_frame_id == Some(id) || frame.get("parentId").is_none());
        if is_main_frame {
            if let Some(loader_id) = frame["loaderId"].as_str() {
                self.loader_id = Some(loader_id.to_owned());
            }
        }
    }
    pub fn is_x_api_url(url: &str) -> bool {
        let Some((scheme, authority_and_path)) = url.split_once("://") else {
            return false;
        };
        if !scheme.eq_ignore_ascii_case("https") {
            return false;
        }
        let path_start = authority_and_path.find(['/', '?', '#']);
        let (authority, suffix) = path_start
            .map(|index| (&authority_and_path[..index], &authority_and_path[index..]))
            .unwrap_or((authority_and_path, ""));
        let host = authority
            .rsplit('@')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let path = suffix.split(['?', '#']).next().unwrap_or("");
        let trusted_host = [
            "x.com",
            "www.x.com",
            "api.x.com",
            "twitter.com",
            "www.twitter.com",
            "api.twitter.com",
        ]
        .contains(&host.as_str());
        let is_graphql = path.starts_with("/i/api/graphql/") || path.starts_with("/graphql/");
        let is_rest_json = ["/i/api/1.1/", "/i/api/2/", "/1.1/", "/2/"]
            .iter()
            .any(|prefix| path.starts_with(prefix))
            && path.ends_with(".json");
        let lower_path = path.to_ascii_lowercase();
        let is_stream = lower_path.ends_with("/statuses/filter.json")
            || lower_path.ends_with("/statuses/sample.json")
            || lower_path.split('/').any(|segment| {
                matches!(
                    segment,
                    "stream" | "streams" | "streaming" | "events" | "live_video"
                ) || segment.starts_with("live_video")
            });
        trusted_host && !is_stream && (is_graphql || is_rest_json)
    }
}

fn api_operation(url: &str) -> Option<&str> {
    let (_, authority_and_path) = url.split_once("://")?;
    let path_start = authority_and_path.find('/')?;
    let path = authority_and_path[path_start..].split(['?', '#']).next()?;
    path.rsplit('/').find(|segment| !segment.is_empty())
}

fn is_core_x_data_url(url: &str) -> bool {
    if !RequestLedger::is_x_api_url(url) {
        return false;
    }
    let Some((_, authority_and_path)) = url.split_once("://") else {
        return false;
    };
    let Some(path_start) = authority_and_path.find('/') else {
        return false;
    };
    let path = authority_and_path[path_start..]
        .split(['?', '#'])
        .next()
        .unwrap_or("");
    if path.starts_with("/i/api/graphql/") || path.starts_with("/graphql/") {
        return api_operation(url).is_some_and(|operation| {
            operation == "TweetDetail"
                || operation == "TweetResultByRestId"
                || operation.starts_with("Article")
        });
    }
    path.contains("/timeline/") && path.ends_with(".json")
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
fn response_body<T: CdpTransport>(
    client: &mut CdpClient<T>,
    request_id: &str,
    secs: u64,
) -> Result<Option<String>, XError> {
    match client.call(
        "Network.getResponseBody",
        json!({"requestId":request_id}),
        None,
        Duration::from_secs(secs),
    ) {
        Ok(body) => Ok(body["body"].as_str().map(str::to_owned)),
        Err(crate::cdp::CdpError::Remote { .. }) => Ok(None),
        Err(error) => Err(XError::Cdp(redact(&error.to_string()))),
    }
}

fn page_load_error(navigation: &Value) -> Option<XError> {
    navigation["errorText"]
        .as_str()
        .filter(|text| !text.is_empty())
        .map(|text| XError::Cdp(format!("page_load_failed: {}", redact(text))))
}

fn note_tweet_result<'a>(tweet: &'a Value, legacy: &'a Value) -> Option<&'a Value> {
    tweet
        .pointer("/note_tweet/note_tweet_results/result")
        .or_else(|| legacy.pointer("/note_tweet/note_tweet_results/result"))
}
pub(crate) fn redact(input: &str) -> String {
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

fn emit_debug_summary(
    dom: &Value,
    ledger: &RequestLedger,
    seen_api: bool,
    roots: usize,
    missing: &[String],
) {
    if std::env::var("XDOG_DEBUG").as_deref() != Ok("1") {
        return;
    }
    eprintln!("{}", debug_summary(dom, ledger, seen_api, roots, missing));
}

fn debug_summary(
    dom: &Value,
    ledger: &RequestLedger,
    seen_api: bool,
    roots: usize,
    missing: &[String],
) -> Value {
    let location = dom["url"]
        .as_str()
        .map(|url| url.split('?').next().unwrap_or(url))
        .map(redact);
    let title = dom["title"].as_str().map(redact);
    let api_requests = ledger
        .request_urls
        .values()
        .filter(|url| RequestLedger::is_x_api_url(url))
        .count();
    let finished = ledger
        .finished
        .iter()
        .filter(|id| {
            ledger
                .request_urls
                .get(*id)
                .is_some_and(|url| RequestLedger::is_x_api_url(url))
        })
        .count();
    let api_ops: BTreeSet<_> = ledger
        .request_urls
        .iter()
        .filter(|(_, url)| RequestLedger::is_x_api_url(url))
        .filter_map(|(id, url)| {
            let operation = api_operation(url)?;
            let status = ledger
                .response_status
                .get(id)
                .map(u16::to_string)
                .unwrap_or_else(|| "unknown".into());
            let state = if ledger.finished.contains(id) {
                "finished"
            } else if ledger.failed.contains(id) {
                "failed"
            } else {
                "pending"
            };
            Some(redact(&format!("{operation}:{status}:{state}")))
        })
        .collect();
    json!({
        "location": location,
        "title": title,
        "seen_api": seen_api,
        "api_requests": api_requests,
        "finished": finished,
        "api_ops": api_ops,
        "roots": roots,
        "dom_text_len": dom["text"].as_str().map(|text| text.chars().count()).unwrap_or(0),
        "dom_body_head": dom["body_head"].as_str().map(redact),
        "missing": missing.iter().map(|reason| redact(reason)).collect::<Vec<_>>(),
    })
}

fn navigation_page_error<T: CdpTransport>(
    client: &mut CdpClient<T>,
    secs: u64,
) -> Result<Option<XError>, XError> {
    let expression = r#"(()=>JSON.stringify({url:location.href,auth:!!document.querySelector('[data-testid="loginButton"],a[href="/login"]'),challenge:!!document.querySelector('iframe[src*=arkose],[data-testid*=captcha],form[action*=challenge]'),warning:!!document.querySelector('[data-testid*=accountSuspended],[data-testid*=accountLock],[data-testid*=account-warning]'),error:!!document.querySelector('[data-testid="error-detail"],[data-testid="emptyState"],[data-testid="error"]')}))()"#;
    let result = command(
        client,
        "Runtime.evaluate",
        json!({"expression":expression,"returnByValue":true}),
        secs,
    )?;
    let status = result
        .pointer("/result/value")
        .and_then(Value::as_str)
        .and_then(|value| serde_json::from_str::<Value>(value).ok())
        .unwrap_or_else(|| result.clone());
    if status["auth"] == true {
        Ok(Some(XError::AuthRequired))
    } else if let Some(location) = status["url"]
        .as_str()
        .filter(|location| location.starts_with("chrome-error://"))
    {
        let location = location.split('?').next().unwrap_or(location);
        Err(XError::Cdp(format!(
            "page_load_failed: {}",
            redact(location)
        )))
    } else if status["challenge"] == true || status["warning"] == true || status["error"] == true {
        Ok(Some(XError::ChallengeDetected))
    } else {
        Ok(None)
    }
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
    client.drain_events();
    let navigation = command(
        client,
        "Page.navigate",
        json!({"url":target.canonical_url}),
        secs,
    )?;
    if let Some(error) = page_load_error(&navigation) {
        return Err(error);
    }
    let mut ledger = RequestLedger::for_loader(navigation["loaderId"].as_str().map(str::to_owned));
    let main_frame_id = navigation["frameId"].as_str();
    let deadline = Instant::now() + Duration::from_secs(secs);
    let quiet_period = Duration::from_millis(options.quiet_ms.max(1));
    let mut last_api_activity = Instant::now();
    let mut seen_api = false;
    let mut next_page_check = Instant::now();
    loop {
        if Instant::now() >= deadline {
            break;
        }
        let events = client
            .poll_events(Duration::from_millis(100))
            .map_err(|e| XError::Cdp(redact(&e.to_string())))?;
        for e in &events {
            let method = e["method"].as_str().unwrap_or("");
            ledger.on_main_frame_navigated(e, main_frame_id);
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
        let now = Instant::now();
        if now >= next_page_check {
            if let Some(error) = navigation_page_error(client, secs)? {
                return Err(error);
            }
            next_page_check = now + Duration::from_millis(250);
        }
        let inflight = ledger.request_urls.iter().any(|(id, url)| {
            RequestLedger::is_x_api_url(url)
                && !ledger.finished.contains(id)
                && !ledger.failed.contains(id)
        });
        let core_complete = ledger.request_urls.iter().any(|(id, url)| {
            is_core_x_data_url(url)
                && ledger.response_status.get(id) == Some(&200)
                && ledger.finished.contains(id)
        });
        let pending_core_response = ledger.request_urls.iter().any(|(id, url)| {
            is_core_x_data_url(url)
                && ledger.response_status.contains_key(id)
                && !ledger.finished.contains(id)
                && !ledger.failed.contains(id)
        });
        if seen_api
            && ((core_complete && !pending_core_response) || !inflight)
            && now.duration_since(last_api_activity) >= quiet_period
        {
            break;
        }
        if events.is_empty() {
            std::thread::sleep(
                Duration::from_millis(10).min(deadline.saturating_duration_since(now)),
            );
        }
    }
    if client.dropped_events() > 0 { /* reflected in completeness below */ }
    let mut roots = Vec::new();
    for id in ledger.finished.iter() {
        if let Some(url) = ledger.request_urls.get(id) {
            if RequestLedger::is_x_api_url(url) {
                ledger.body_attempted.insert(id.clone());
                if let Some(text) = response_body(client, id, secs)? {
                    if let Ok(v) = serde_json::from_str::<Value>(&text) {
                        ledger.bodies.insert(id.clone(), v.clone());
                        roots.push(v)
                    }
                }
            }
        }
    }
    let expression = r#"(()=>{const a=document.querySelector('[data-testid="twitterArticleRichTextView"]');const t=document.querySelector('[data-testid="tweetText"]');const article=document.querySelector('main article');const langText=article?[...article.querySelectorAll('[lang]')].map(e=>e.innerText||'').filter(s=>s.trim()).join('\n'):'';const cleanArticle=article?article.cloneNode(true):null;if(cleanArticle)cleanArticle.querySelectorAll('[role="group"],[data-testid="reply"],[data-testid="retweet"],[data-testid="like"],[data-testid="bookmark"],[data-testid="views"],[data-testid="share"]').forEach(e=>e.remove());const articleText=cleanArticle?.innerText||'';const userName=article?.querySelector('[data-testid="User-Name"]');const authorFromNode=userName?[...userName.querySelectorAll('span')].map(e=>(e.innerText||'').trim()).find(s=>s&&!s.startsWith('@')&&!/^\d+[smhd]$/i.test(s)):null;const titleAuthor=document.title.match(/^X 上的\s*(.+?)[：:]/)?.[1]?.trim()||document.title.match(/^(.+?)\s+on X:/)?.[1]?.trim()||null;const author=authorFromNode||titleAuthor||null;const media=article?[...article.querySelectorAll('img[src*="pbs.twimg.com/media/"]')].map(img=>({url:img.currentSrc||img.src,alt:img.alt||null,kind:'image'})).filter(m=>m.url&&!m.url.includes('/profile_images/')&&!m.url.includes('/emoji/')):[];const links=article?[...article.querySelectorAll('a[href^="https://"]')].map(link=>({url:link.href,display_url:(link.innerText||'').trim()||null,host:(()=>{try{return new URL(link.href).hostname.toLowerCase()}catch(_){return ''}})()})).filter(link=>link.host&&!['x.com','twitter.com'].some(host=>link.host===host||link.host.endsWith('.'+host))).map(({url,display_url})=>({url,display_url})):[];const blocks=a?[...a.querySelectorAll('h1,h2,h3,p,li,pre,table,blockquote,[data-media-id]')].map(e=>({kind:e.tagName.toLowerCase(),text:e.innerText||'',media_id:e.getAttribute('data-media-id'),url:e.querySelector('a')?.href||null})):[];const tweets=[...document.querySelectorAll('[data-testid="tweet"]')].map(e=>({id:e.querySelector('a[href*="/status/"]')?.href?.match(/status\/(\d+)/)?.[1]||'',author:e.querySelector('[data-testid="User-Name"] a')?.getAttribute('href')||'',text:e.querySelector('[data-testid="tweetText"]')?.innerText||''}));const more=!!document.querySelector('[data-testid*="ShowMore"],[data-testid*="showMore"]');const body_head=(document.body?.innerText||'').replace(/\s+/g,' ').slice(0,160);return JSON.stringify({title:document.title,author,text:a?.innerText||t?.innerText||langText||articleText,media,links,body_head,article:!!a,blocks,thread:tweets,thread_has_more:more,html:a?.innerHTML||'',url:location.href,auth:!!document.querySelector('[data-testid="loginButton"]'),challenge:!!document.querySelector('iframe[src*=arkose], [data-testid*=captcha]'),warning:!!document.querySelector('[data-testid*="accountSuspended"],[data-testid*="accountLock"],[data-testid*="account-warning"]')})})()"#;
    let expression = expression
        .replace(
            "const article=document.querySelector('main article');",
            r#"const article=document.querySelector('main article');const targetId='__XDOG_TARGET_ID__';const roleQuoteNode=article?[...article.querySelectorAll('[role="link"]')].find(node=>{if(node===article)return false;const href=node.querySelector('a[href*="/status/"],a[href*="/i/article/"]')?.getAttribute('href')||'';const match=href.match(/\/status\/(\d+)|\/i\/article\/(\d+)/);return (match&&(match[1]||match[2])!==targetId)||(!href&&(node.innerText||'').trim().length>0)}):null;const quoteLinkCandidate=article?[...article.querySelectorAll('a[href*="/status/"],a[href*="/i/article/"]')].find(link=>{const href=link.getAttribute('href')||'';const match=href.match(/\/status\/(\d+)|\/i\/article\/(\d+)/);return match&&(match[1]||match[2])!==targetId&&!link.closest('time,[data-testid="User-Name"],[data-testid="tweetText"]')}):null;const quoteNode=roleQuoteNode||quoteLinkCandidate?.closest('[role="link"]')||(quoteLinkCandidate?.closest('article')!==article?quoteLinkCandidate?.closest('article'):quoteLinkCandidate?.parentElement?.parentElement);const quoteAnchor=quoteNode?.querySelector('a[href*="/status/"],a[href*="/i/article/"]')||quoteLinkCandidate;const quoteHref=quoteAnchor?.href||null;const quoteMatch=(quoteAnchor?.getAttribute('href')||'').match(/\/status\/(\d+)|\/i\/article\/(\d+)/);const quote=quoteNode?{id:quoteMatch?(quoteMatch[1]||quoteMatch[2]):null,url:quoteHref,text:(quoteNode.innerText||'').trim()||null,has_article_or_more:!!quoteHref?.includes('/i/article/')||!!quoteNode.querySelector('[data-testid*="ShowMore"],[data-testid*="showMore"]')}:null;"#,
        )
        .replace("__XDOG_TARGET_ID__", &target.id)
        .replace(
            "const langText=article?",
            r#"const cleanArticle=article?article.cloneNode(true):null;if(quote?.url){const quoteLink=[...cleanArticle.querySelectorAll('a[href]')].find(link=>link.href===quote.url);const quoteArticle=quoteLink?.closest('article');const quoteCard=quoteLink?.closest('[role="link"]')||(quoteArticle&&quoteArticle!==cleanArticle?quoteArticle:quoteLink?.parentElement?.parentElement);if(quoteCard&&quoteCard!==cleanArticle)quoteCard.remove()}if(quote?.text){const quoteTextCard=[...cleanArticle.querySelectorAll('[role="link"]')].find(node=>(node.innerText||'').trim()===quote.text);if(quoteTextCard&&quoteTextCard!==cleanArticle)quoteTextCard.remove()}if(cleanArticle)cleanArticle.querySelectorAll('style,script,noscript,svg').forEach(e=>e.remove());const langText=cleanArticle?"#,
        )
        .replace(
            "const cleanArticle=article?article.cloneNode(true):null;if(cleanArticle)cleanArticle.querySelectorAll('[role=\"group\"],",
            "if(cleanArticle)cleanArticle.querySelectorAll('[role=\"group\"],",
        )
        .replace(
            "const articleText=cleanArticle?.innerText||'';",
            "const cleanRichText=cleanArticle?.querySelector('[data-testid=\"twitterArticleRichTextView\"]');const cleanTweetText=cleanArticle?.querySelector('[data-testid=\"tweetText\"]');const articleText=cleanRichText?.innerText||cleanArticle?.innerText||'';",
        )
        .replace(
            "text:a?.innerText||t?.innerText||langText||articleText",
            "text:cleanRichText?.innerText||cleanTweetText?.innerText||t?.innerText||langText||articleText",
        )
        .replace("author,text:cleanRichText", "author,quote,text:cleanRichText");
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
    let root_count = roots.len();
    let mut gathered = roots;
    if !gathered.contains(&root) {
        gathered.push(root);
    }
    root = json!({"thread_has_more":thread_more,"article":article_media,"results":gathered});
    let mut doc = match parse_document(&target, url, &root, &domval, options.max_scrolls) {
        Ok(document) => document,
        Err(error) => {
            emit_debug_summary(
                &domval,
                &ledger,
                seen_api,
                root_count,
                &["document_parse_failed".into()],
            );
            return Err(error);
        }
    };
    let quote_target = truncated_quote(&root, &target.id)
        .filter(|(_, id)| id != &target.id)
        .or_else(|| {
            graphql_quote_missing(&root, &target.id)
                .then(|| dom_quote_target(&domval, &target.id))
                .flatten()
        });
    if let Some((quote_url, quote_id)) = quote_target {
        match fetch_quote_depth1(client, &quote_url, &quote_id, secs)? {
            Some(capture) => complete_quote(&mut doc, &quote_url, capture),
            None => mark_quote_unavailable(&mut doc, &quote_url),
        }
    }
    if client.dropped_events() > 0 {
        doc.completeness = Completeness::Partial;
        doc.missing_reasons.push("cdp_events_dropped".into());
    }
    emit_debug_summary(&domval, &ledger, seen_api, root_count, &doc.missing_reasons);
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
            ledger.on_main_frame_navigated(&event, None);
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
            .filter(|id| !ledger.body_attempted.contains(*id))
            .cloned()
            .collect();
        for id in finished {
            if ledger
                .request_urls
                .get(&id)
                .is_some_and(|u| RequestLedger::is_x_api_url(u))
            {
                ledger.body_attempted.insert(id.clone());
                if let Some(raw) = response_body(client, &id, capture.secs)? {
                    if let Ok(value) = serde_json::from_str::<Value>(&raw) {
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
    let q = unwrap_visibility_tweet(tweet.pointer("/quoted_status_result/result")?);
    let expandable = q
        .pointer("/note_tweet/note_tweet_results/result/is_expandable")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || q.pointer("/legacy/note_tweet/note_tweet_results/result/is_expandable")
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

#[derive(Debug, Default)]
struct QuoteCapture {
    text: Option<String>,
    media: Vec<MediaItem>,
    links: Vec<LinkItem>,
}

fn graphql_quote_missing(root: &Value, target_id: &str) -> bool {
    find_tweet(root, target_id)
        .and_then(|tweet| tweet.pointer("/quoted_status_result/result").cloned())
        .is_none()
}

fn dom_quote_target(dom: &Value, target_id: &str) -> Option<(String, String)> {
    let quote = dom.get("quote")?;
    let url = quote["url"].as_str()?;
    let target = normalize_url(url).ok()?;
    let id = quote["id"].as_str().unwrap_or(&target.id);
    (id != target_id).then(|| (url.to_owned(), id.to_owned()))
}

fn contains_tombstone(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            value["__typename"].as_str() == Some("TweetTombstone")
                || fields.values().any(contains_tombstone)
        }
        Value::Array(values) => values.iter().any(contains_tombstone),
        _ => false,
    }
}

fn complete_quote(document: &mut XDocument, url: &str, capture: QuoteCapture) {
    let quote = document.quote.get_or_insert(QuoteItem {
        url: Some(url.to_owned()),
        text: None,
        state: AspectState::Partial,
    });
    if quote.url.is_none() {
        quote.url = Some(url.to_owned());
    }
    if capture.text.is_some() {
        quote.text = capture.text;
        quote.state = AspectState::Complete;
        document.aspect_status.quote = AspectState::Complete;
        document.missing_reasons.retain(|reason| {
            reason != "quoted_content_unavailable" && reason != "quoted_content_truncated"
        });
    }
    let mut media_urls: BTreeSet<String> = document
        .media
        .iter()
        .map(|media| media.url.clone())
        .collect();
    for mut media in capture.media {
        if media_urls.insert(media.url.clone()) {
            media.unmatched = false;
            document.media.push(media);
        }
    }
    let mut link_urls: BTreeSet<String> =
        document.links.iter().map(|link| link.url.clone()).collect();
    for link in capture.links {
        if link_urls.insert(link.url.clone()) {
            document.links.push(link);
        }
    }
    if !document.media.is_empty() && document.aspect_status.media == AspectState::NotApplicable {
        document.aspect_status.media = AspectState::Complete;
    }
    if !document.links.is_empty() && document.aspect_status.links == AspectState::NotApplicable {
        document.aspect_status.links = AspectState::Complete;
    }
    if document.missing_reasons.is_empty() {
        document.completeness = Completeness::Full;
    }
}

fn mark_quote_unavailable(document: &mut XDocument, url: &str) {
    let quote = document.quote.get_or_insert(QuoteItem {
        url: Some(url.to_owned()),
        text: None,
        state: AspectState::Unavailable,
    });
    quote.url.get_or_insert_with(|| url.to_owned());
    quote.state = AspectState::Unavailable;
    document.aspect_status.quote = AspectState::Unavailable;
    document
        .missing_reasons
        .retain(|reason| reason != "quoted_content_truncated");
    if !document
        .missing_reasons
        .iter()
        .any(|reason| reason == "quoted_content_unavailable")
    {
        document
            .missing_reasons
            .push("quoted_content_unavailable".into());
    }
    document.completeness = Completeness::Partial;
}

fn fetch_quote_depth1<T: CdpTransport>(
    client: &mut CdpClient<T>,
    url: &str,
    id: &str,
    secs: u64,
) -> Result<Option<QuoteCapture>, XError> {
    let target = normalize_url(url)?;
    if target.id != id {
        return Ok(None);
    }
    client.drain_events();
    let navigation = command(client, "Page.navigate", json!({"url":url}), secs)?;
    if let Some(error) = page_load_error(&navigation) {
        return Err(error);
    }
    let mut ledger = RequestLedger::for_loader(navigation["loaderId"].as_str().map(str::to_owned));
    let main_frame_id = navigation["frameId"].as_str();
    let dom_expression = r#"(()=>{const article=document.querySelector('main article');const clone=article?article.cloneNode(true):null;if(clone)clone.querySelectorAll('style,script,noscript,svg,[role="group"],[data-testid="reply"],[data-testid="retweet"],[data-testid="like"],[data-testid="bookmark"],[data-testid="views"],[data-testid="share"]').forEach(e=>e.remove());const rich=clone?.querySelector('[data-testid="twitterArticleRichTextView"]');const tweet=clone?.querySelector('[data-testid="tweetText"]');const text=rich?.innerText||tweet?.innerText||clone?.innerText||'';const media=clone?[...clone.querySelectorAll('img[src*="pbs.twimg.com/media/"]')].map(img=>({url:img.currentSrc||img.src,alt:img.alt||null,kind:'image'})).filter(item=>item.url&&!item.url.includes('/profile_images/')&&!item.url.includes('/emoji/')):[];const links=clone?[...clone.querySelectorAll('a[href^="https://"]')].map(link=>({url:link.href,display_url:(link.innerText||'').trim()||null})).filter(item=>item.url&&!['x.com','twitter.com'].some(host=>new URL(item.url).hostname.toLowerCase()===host||new URL(item.url).hostname.toLowerCase().endsWith('.'+host))):[];const blocks=rich?[...rich.querySelectorAll('h1,h2,h3,p,li,pre,table,blockquote,[data-media-id]')].map(e=>({kind:e.tagName.toLowerCase(),text:e.innerText||'',media_id:e.getAttribute('data-media-id'),url:e.querySelector('a')?.href||null})):[];return JSON.stringify({url:location.href,title:document.title,text,media,links,blocks,article:!!rich,auth:!!document.querySelector('[data-testid="loginButton"],a[href="/login"]'),challenge:!!document.querySelector('iframe[src*=arkose],[data-testid*=captcha],form[action*=challenge]'),warning:!!document.querySelector('[data-testid*="accountSuspended"],[data-testid*="accountLock"],[data-testid*="account-warning"]'),unavailable:!!document.querySelector('[data-testid*="tombstone"],[data-testid*="unavailable"],[data-testid*="protected"]')})})()"#;
    let deadline = Instant::now() + Duration::from_secs(secs.max(1));
    let mut next_dom_check = Instant::now();
    let mut last_api_activity = Instant::now();
    let mut seen_api = false;
    let mut prior_dom_signature: Option<String> = None;
    let mut stable_dom_checks = 0u8;
    let mut state = Value::Null;
    loop {
        let events = client
            .poll_events(Duration::from_millis(100))
            .map_err(|e| XError::Cdp(redact(&e.to_string())))?;
        for event in events {
            let method = event["method"].as_str().unwrap_or("");
            ledger.on_main_frame_navigated(&event, main_frame_id);
            if method == "Network.requestWillBeSent"
                && event
                    .pointer("/params/request/url")
                    .and_then(Value::as_str)
                    .is_some_and(RequestLedger::is_x_api_url)
            {
                seen_api = true;
            }
            let request_id = event["params"]["requestId"].as_str().unwrap_or("");
            if RequestLedger::is_x_api_url(
                ledger
                    .request_urls
                    .get(request_id)
                    .map(String::as_str)
                    .unwrap_or(""),
            ) {
                last_api_activity = Instant::now();
            }
            ledger.on_event(&event);
            if method == "Network.responseReceived"
                && event
                    .pointer("/params/response/status")
                    .and_then(Value::as_u64)
                    == Some(429)
            {
                return Err(XError::RateLimited);
            }
        }
        let now = Instant::now();
        if now >= next_dom_check {
            state = runtime_value(client, dom_expression, secs)?;
            if let Some(location) = state["url"]
                .as_str()
                .filter(|location| location.starts_with("chrome-error://"))
            {
                let location = location.split('?').next().unwrap_or(location);
                return Err(XError::Cdp(format!(
                    "page_load_failed: {}",
                    redact(location)
                )));
            }
            if state["auth"] == true {
                return Err(XError::AuthRequired);
            }
            if state["challenge"] == true || state["warning"] == true {
                return Err(XError::ChallengeDetected);
            }
            if state["unavailable"] == true {
                return Ok(None);
            }
            let text = state["text"].as_str().unwrap_or("");
            let signature = json!([
                text,
                state["media"].as_array().map(Vec::len).unwrap_or(0),
                state["links"].as_array().map(Vec::len).unwrap_or(0),
                state["blocks"].as_array().map(Vec::len).unwrap_or(0)
            ])
            .to_string();
            if !text.trim().is_empty() && prior_dom_signature.as_deref() == Some(signature.as_str())
            {
                stable_dom_checks = stable_dom_checks.saturating_add(1);
            } else {
                stable_dom_checks = 0;
            }
            prior_dom_signature = Some(signature);
            next_dom_check = now + Duration::from_millis(250);
        }
        let core_complete = ledger.request_urls.iter().any(|(request_id, request_url)| {
            is_core_x_data_url(request_url)
                && ledger.response_status.get(request_id) == Some(&200)
                && ledger.finished.contains(request_id)
        });
        let pending_core_response = ledger.request_urls.iter().any(|(request_id, request_url)| {
            is_core_x_data_url(request_url)
                && ledger.response_status.contains_key(request_id)
                && !ledger.finished.contains(request_id)
                && !ledger.failed.contains(request_id)
        });
        let inflight = ledger.request_urls.iter().any(|(request_id, request_url)| {
            RequestLedger::is_x_api_url(request_url)
                && !ledger.finished.contains(request_id)
                && !ledger.failed.contains(request_id)
        });
        let api_quiet = now.duration_since(last_api_activity) >= Duration::from_millis(900);
        if (core_complete && !pending_core_response && api_quiet)
            || (stable_dom_checks >= 2 && !pending_core_response)
            || (seen_api && !inflight && api_quiet)
            || now >= deadline
        {
            break;
        }
    }
    if let Some(location) = state["url"]
        .as_str()
        .filter(|location| location.starts_with("chrome-error://"))
    {
        let location = location.split('?').next().unwrap_or(location);
        return Err(XError::Cdp(format!(
            "page_load_failed: {}",
            redact(location)
        )));
    }
    if state["auth"] == true {
        return Err(XError::AuthRequired);
    }
    if state["challenge"] == true || state["warning"] == true {
        return Err(XError::ChallengeDetected);
    }
    let mut roots = Vec::new();
    for request_id in ledger.finished.iter() {
        if ledger
            .request_urls
            .get(request_id)
            .is_some_and(|u| RequestLedger::is_x_api_url(u))
        {
            if let Some(text) = response_body(client, request_id, secs)? {
                if let Ok(value) = serde_json::from_str::<Value>(&text) {
                    roots.push(value);
                }
            }
        }
    }
    if state["unavailable"] == true || roots.iter().any(contains_tombstone) {
        return Ok(None);
    }
    let article = roots
        .iter()
        .find_map(|root| root.get("article").cloned())
        .unwrap_or(Value::Null);
    let aggregate = json!({"results":roots,"article":article});
    let mut capture = QuoteCapture {
        text: state["text"]
            .as_str()
            .filter(|text| !text.trim().is_empty())
            .map(str::to_owned),
        ..QuoteCapture::default()
    };
    if let Ok(parsed) = parse_document(&target, url, &aggregate, &state, 0) {
        if !parsed.text.trim().is_empty() {
            capture.text = Some(parsed.text);
        }
        capture.media.extend(parsed.media);
        capture.media.extend(parsed.unmatched_media);
        capture.links.extend(parsed.links);
    }
    Ok(capture.text.is_some().then_some(capture))
}

fn parse_document(
    target: &XTarget,
    source: &str,
    root: &Value,
    dom: &Value,
    max_scrolls: u32,
) -> Result<XDocument, XError> {
    let tweet = find_tweet(root, target.id.as_str())
        .or_else(|| root.get("tweet").filter(|v| !v.is_null()).cloned())
        .map(|tweet| unwrap_visibility_tweet(&tweet).clone());
    let legacy = tweet
        .as_ref()
        .and_then(|v| v.get("legacy"))
        .or(tweet.as_ref())
        .unwrap_or(root);
    let note_result = tweet
        .as_ref()
        .and_then(|tweet| note_tweet_result(tweet, legacy));
    let note_text = note_result
        .and_then(|note| note.get("text"))
        .and_then(Value::as_str);
    let note_expandable = note_result
        .and_then(|note| note.get("is_expandable"))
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
        .or_else(|| {
            let user_id = legacy["user_id_str"].as_str()?;
            let user = find_global_user(root, user_id)?;
            user["name"]
                .as_str()
                .or_else(|| user["screen_name"].as_str())
        })
        .or_else(|| {
            dom["author"]
                .as_str()
                .filter(|name| !name.trim().is_empty())
        })
        .or_else(|| dom["title"].as_str().and_then(author_from_title))
        .unwrap_or("Unknown author")
        .to_owned();
    let title = dom["title"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{}: {}", author, text.chars().take(80).collect::<String>()));
    let mut links = Vec::new();
    let mut link_urls = BTreeSet::new();
    let legacy_urls = legacy.pointer("/entities/urls").and_then(Value::as_array);
    let note_urls = note_result
        .and_then(|note| note.pointer("/entity_set/urls"))
        .and_then(Value::as_array);
    for urls in [legacy_urls, note_urls].into_iter().flatten() {
        for u in urls {
            if let Some(url) = u["expanded_url"].as_str() {
                if link_urls.insert(url.to_owned()) {
                    links.push(LinkItem {
                        url: url.into(),
                        display_url: u["display_url"].as_str().map(str::to_owned),
                    });
                }
            }
        }
    }
    if links.is_empty() {
        if let Some(dom_links) = dom["links"].as_array() {
            for item in dom_links {
                let Some(url) = item["url"]
                    .as_str()
                    .filter(|url| is_external_https_link(url))
                else {
                    continue;
                };
                if link_urls.insert(url.to_owned()) {
                    links.push(LinkItem {
                        url: url.into(),
                        display_url: item["display_url"].as_str().map(str::to_owned),
                    });
                }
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
    if media.is_empty() {
        if let Some(dom_media) = dom["media"].as_array() {
            let mut seen = BTreeSet::new();
            for item in dom_media {
                let Some(url) = item["url"].as_str().and_then(original_media_url) else {
                    continue;
                };
                if seen.insert(url.clone()) {
                    media.push(MediaItem {
                        id: None,
                        kind: "image".into(),
                        url,
                        alt_text: item["alt"].as_str().map(str::to_owned),
                        unmatched: false,
                    });
                }
            }
        }
    }
    let mut quote = None;
    let mut aspect_quote = AspectState::NotApplicable;
    if let Some(q) = tweet
        .as_ref()
        .and_then(|v| v.pointer("/quoted_status_result/result"))
    {
        let q = unwrap_visibility_tweet(q);
        let ql = &q["legacy"];
        let qurl = format!(
            "https://x.com/i/web/status/{}",
            q["rest_id"]
                .as_str()
                .or_else(|| ql["id_str"].as_str())
                .unwrap_or("unknown")
        );
        let truncated = q
            .pointer("/note_tweet/note_tweet_results/result/is_expandable")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || q.pointer("/legacy/note_tweet/note_tweet_results/result/is_expandable")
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
                text: note_tweet_result(q, ql)
                    .and_then(|note| note.get("text"))
                    .and_then(Value::as_str)
                    .or_else(|| ql["full_text"].as_str())
                    .map(str::to_owned),
                state: AspectState::Partial,
            });
            aspect_quote = AspectState::Partial;
            missing.push("quoted_content_truncated".into());
        } else {
            quote = Some(QuoteItem {
                url: Some(qurl),
                text: note_tweet_result(q, ql)
                    .and_then(|note| note.get("text"))
                    .and_then(Value::as_str)
                    .or_else(|| ql["full_text"].as_str())
                    .map(str::to_owned),
                state: AspectState::Complete,
            });
            aspect_quote = AspectState::Complete;
        }
    }
    if quote.is_none() {
        if let Some(quote_dom) = dom.get("quote").filter(|value| !value.is_null()) {
            let quote_url = quote_dom["url"].as_str().map(str::to_owned);
            let quote_text = quote_dom["text"].as_str().map(str::to_owned);
            if quote_url.is_some() || quote_text.is_some() {
                quote = Some(QuoteItem {
                    url: quote_url,
                    text: quote_text,
                    state: AspectState::Partial,
                });
                aspect_quote = AspectState::Partial;
                missing.push("quoted_content_truncated".into());
            }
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
    let links_applicable = !links.is_empty();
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
            note_tweet: if note_result.is_none() {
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
            links: if links_applicable {
                AspectState::Complete
            } else {
                AspectState::NotApplicable
            },
        },
        missing_reasons: missing,
    })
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
    let target_legacy = target.get("legacy").unwrap_or(&target);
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
        let legacy = root.get("legacy").unwrap_or(root);
        let has_tweet_fields = root.get("legacy").is_some()
            || (root["id_str"].is_string()
                && root["user_id_str"].is_string()
                && root["conversation_id_str"].is_string()
                && (root["full_text"].is_string() || root["text"].is_string()));
        if has_tweet_fields {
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
                                .or_else(|| legacy["text"].as_str())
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
        if root["__typename"] == "TweetWithVisibilityResults" {
            if let Some(tweet) = root.get("tweet") {
                if let Some(found) = find_tweet(tweet, id) {
                    return Some(found);
                }
            }
        }
        let has_graphql_content = root.get("legacy").is_some();
        let has_rest_content = root["full_text"].is_string()
            || root["text"].is_string()
            || root.get("note_tweet").is_some();
        if (root["rest_id"].as_str() == Some(id) || root["id_str"].as_str() == Some(id))
            && (has_graphql_content || has_rest_content)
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

fn find_global_user<'a>(root: &'a Value, user_id: &str) -> Option<&'a Value> {
    if let Some(user) = root
        .pointer("/globalObjects/users")
        .and_then(|users| users.get(user_id))
    {
        return Some(user);
    }
    match root {
        Value::Object(fields) => fields
            .values()
            .find_map(|value| find_global_user(value, user_id)),
        Value::Array(values) => values
            .iter()
            .find_map(|value| find_global_user(value, user_id)),
        _ => None,
    }
}

fn author_from_title(title: &str) -> Option<&str> {
    title
        .strip_prefix("X 上的 ")
        .and_then(|rest| rest.split(['：', ':']).next())
        .or_else(|| title.split_once(" on X:").map(|(name, _)| name))
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

fn original_media_url(url: &str) -> Option<String> {
    let (base, query) = url.split_once('?').unwrap_or((url, ""));
    if !base.starts_with("https://pbs.twimg.com/media/")
        || base.contains("/profile_images/")
        || base.contains("/emoji/")
    {
        return None;
    }
    let mut params: Vec<_> = query
        .split('&')
        .filter(|part| !part.is_empty() && !part.starts_with("name="))
        .collect();
    params.push("name=orig");
    Some(format!("{base}?{}", params.join("&")))
}

fn is_external_https_link(url: &str) -> bool {
    let Some(authority) = url
        .strip_prefix("https://")
        .and_then(|rest| rest.split(['/', '?', '#']).next())
    else {
        return false;
    };
    let host = authority
        .rsplit('@')
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    !host.is_empty()
        && !["x.com", "twitter.com"]
            .iter()
            .any(|domain| host == *domain || host.ends_with(&format!(".{domain}")))
}

fn unwrap_visibility_tweet(tweet: &Value) -> &Value {
    if tweet["__typename"] == "TweetWithVisibilityResults" {
        tweet.get("tweet").unwrap_or(tweet)
    } else {
        tweet
    }
}

#[cfg(test)]
mod test;
