use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    fs,
    path::Path,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use xdog::{
    cdp::{CdpClient, CdpError, CdpTransport},
    cli::{self, FetchBackend},
    x::{self, FetchOptions, XDocument, XError},
};

struct FixturePipe {
    incoming: VecDeque<String>,
    fixture: Value,
}
impl CdpTransport for FixturePipe {
    fn send_frame(&mut self, frame: &str) -> Result<(), CdpError> {
        let req: Value = serde_json::from_str(frame).unwrap();
        let id = req["id"].as_u64().unwrap();
        let result = if req["method"] == "Runtime.evaluate" {
            json!({"result":{"value":json!({"fixture":self.fixture}).to_string()}})
        } else if req["method"] == "Page.navigate" {
            json!({"loaderId":"loader"})
        } else if req["method"] == "Network.getResponseBody" {
            json!({"body":self.fixture.to_string()})
        } else {
            json!({})
        };
        self.incoming
            .push_back(json!({"id":id,"result":result}).to_string());
        if req["method"] == "Page.navigate" {
            for event in [
                json!({"method":"Network.requestWillBeSent","params":{"requestId":"request","loaderId":"loader","request":{"url":"https://x.com/i/api/graphql/hash/TweetDetail?variables=%7B%7D"}}}),
                json!({"method":"Network.responseReceived","params":{"requestId":"request","loaderId":"loader","response":{"status":200}}}),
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
struct Offline;
impl FetchBackend for Offline {
    fn fetch(
        &mut self,
        url: &str,
        options: FetchOptions,
        _: &Path,
        _: Option<&Path>,
        _: bool,
        _: bool,
    ) -> Result<XDocument, XError> {
        let fixture = json!({"tweet":{"rest_id":"42","legacy":{"id_str":"42","full_text":"offline fixture body","entities":{"urls":[]},"extended_entities":{"media":[]}}}});
        let mut c = CdpClient::new(FixturePipe {
            incoming: VecDeque::new(),
            fixture,
        });
        x::fetch_url(&mut c, url, options)
    }
    fn login(&mut self, _: &Path, _: Option<&Path>, _: bool) -> Result<(), String> {
        Ok(())
    }
}
#[test]
fn offline_fetch_runs_cli_cdp_x_and_atomic_output() {
    let dir = std::env::temp_dir().join(format!(
        "xdog-e2e-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).unwrap();
    let output = dir.join("result.md");
    let args = [
        "xdog".to_string(),
        "fetch".into(),
        "https://x.com/a/status/42".into(),
        "--data-dir".into(),
        dir.to_string_lossy().into(),
        "--out".into(),
        output.to_string_lossy().into(),
    ];
    let run = cli::run(args, &mut Offline);
    assert_eq!(run.code, 0);
    let body = fs::read_to_string(output).unwrap();
    assert!(body.contains("offline fixture body"));
    assert!(body.contains("https://x.com/a/status/42"));
    fs::remove_dir_all(dir).unwrap();
}
