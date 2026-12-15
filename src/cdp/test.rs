use super::*;
use std::io::Cursor;

struct BrokenWriter;
impl Write for BrokenWriter {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("write failed"))
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Err(std::io::Error::other("flush failed"))
    }
}

struct BrokenReader;
impl Read for BrokenReader {
    fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("read failed"))
    }
}

#[test]
fn pipe_transport_nul_framing_eof_and_limits() {
    let mut writer = Vec::new();
    let mut tx = PipeTransport::with_limits(&mut writer, Cursor::new(b"{\"x\":1}\0".to_vec()), 32);
    tx.send_frame("{}").unwrap();
    assert_eq!(
        tx.recv_frame(Instant::now() + Duration::from_secs(1))
            .unwrap(),
        "{\"x\":1}"
    );
    assert!(matches!(tx.send_frame("a\0b"), Err(CdpError::Protocol(_))));
    drop(tx);
    assert_eq!(writer, b"{}\0");
    let mut eof = PipeTransport::new(Vec::<u8>::new(), Cursor::new(Vec::<u8>::new()));
    assert_eq!(
        eof.recv_frame(Instant::now() + Duration::from_secs(1)),
        Err(CdpError::Closed)
    );
    let mut cut = PipeTransport::new(Vec::<u8>::new(), Cursor::new(b"{".to_vec()));
    assert!(matches!(
        cut.recv_frame(Instant::now() + Duration::from_secs(1)),
        Err(CdpError::Protocol(_))
    ));
}

struct Fake {
    incoming: std::collections::VecDeque<String>,
    outgoing: Vec<String>,
}
impl CdpTransport for Fake {
    fn send_frame(&mut self, f: &str) -> Result<(), CdpError> {
        self.outgoing.push(f.into());
        Ok(())
    }
    fn recv_frame(&mut self, _: Instant) -> Result<String, CdpError> {
        self.incoming.pop_front().ok_or(CdpError::Timeout)
    }
}
fn event(method: &str, id: u64) -> String {
    json!({"method":method,"params":{"n":id}}).to_string()
}

#[test]
fn client_buffers_network_events_and_matches_responses() {
    let fake = Fake {
        incoming: [
            event("Network.responseReceived", 1),
            event("Network.loadingFinished", 2),
            json!({"id":1,"result":{"ok":true}}).to_string(),
            json!({"id":2,"error":{"code":-1,"message":"bad"}}).to_string(),
        ]
        .into(),
        outgoing: vec![],
    };
    let mut c = CdpClient::new(fake);
    assert_eq!(
        c.call("A", json!({}), None, Duration::from_secs(1))
            .unwrap()["ok"],
        true
    );
    assert!(matches!(
        c.call("B", json!({}), None, Duration::from_secs(1)),
        Err(CdpError::Remote { code: -1, .. })
    ));
    let ev = c.drain_events();
    assert_eq!(ev.len(), 2);
    assert_eq!(ev[0]["method"], "Network.responseReceived");
    assert!(c.drain_events().is_empty());
}

#[test]
fn event_queue_overflow_prioritizes_network_events() {
    let fake = Fake {
        incoming: [
            event("Runtime.consoleAPICalled", 1),
            event("Runtime.consoleAPICalled", 2),
            event("Runtime.consoleAPICalled", 3),
            event("Network.loadingFinished", 4),
            json!({"id":1,"result":{}}).to_string(),
        ]
        .into(),
        outgoing: vec![],
    };
    let mut c = CdpClient::with_event_limit(fake, 2);
    c.call("A", json!({}), None, Duration::from_secs(1))
        .unwrap();
    assert!(c.dropped_events() > 0);
    assert!(c
        .drain_events()
        .iter()
        .any(|e| e["method"] == "Network.loadingFinished"));
}

#[cfg(unix)]
#[test]
fn poll_events_respects_deadline() {
    use std::{io::Write, os::fd::AsRawFd, os::unix::net::UnixStream};
    let (mut peer, stream) = UnixStream::pair().unwrap();
    let fd = stream.as_raw_fd();
    peer.write_all(
        format!(
            "{}\0{}\0",
            event("Network.loadingFinished", 1),
            event("Network.responseReceived", 2)
        )
        .as_bytes(),
    )
    .unwrap();
    let transport = PipeTransport::new(stream.try_clone().unwrap(), stream).with_poll_fd(fd);
    let mut c = CdpClient::new(transport);
    assert_eq!(c.poll_events(Duration::from_millis(20)).unwrap().len(), 2);
    let before = Instant::now();
    assert!(c.poll_events(Duration::from_millis(20)).unwrap().is_empty());
    assert!(before.elapsed() >= Duration::from_millis(10));
}

#[test]
fn pipe_rejects_oversized_invalid_utf8_and_transport_failures() {
    let mut too_long =
        PipeTransport::with_limits(Vec::<u8>::new(), Cursor::new(Vec::<u8>::new()), 2);
    assert!(matches!(
        too_long.send_frame("long"),
        Err(CdpError::Protocol(_))
    ));
    let mut failed_write = PipeTransport::new(BrokenWriter, Cursor::new(Vec::<u8>::new()));
    assert!(matches!(
        failed_write.send_frame("x"),
        Err(CdpError::Transport(_))
    ));
    let mut failed_flush = PipeTransport::new(BrokenWriter, Cursor::new(Vec::<u8>::new()));
    assert!(matches!(
        failed_flush.send_frame(""),
        Err(CdpError::Transport(_))
    ));
    let mut bad_utf8 = PipeTransport::new(Vec::<u8>::new(), Cursor::new(vec![0xff, 0]));
    assert!(matches!(
        bad_utf8.recv_frame(Instant::now() + Duration::from_secs(1)),
        Err(CdpError::Protocol(_))
    ));
    let mut too_long =
        PipeTransport::with_limits(Vec::<u8>::new(), Cursor::new(b"abc\0".to_vec()), 2);
    assert!(matches!(
        too_long.recv_frame(Instant::now() + Duration::from_secs(1)),
        Err(CdpError::Protocol(_))
    ));
    let mut failed_read = PipeTransport::new(Vec::<u8>::new(), BrokenReader);
    assert!(matches!(
        failed_read.recv_frame(Instant::now() + Duration::from_secs(1)),
        Err(CdpError::Transport(_))
    ));
}

#[cfg(unix)]
#[test]
fn poll_errors_close_invalid_pipe_and_zero_deadline_times_out() {
    let mut invalid =
        PipeTransport::new(Vec::<u8>::new(), Cursor::new(b"x\0".to_vec())).with_poll_fd(i32::MAX);
    assert_eq!(
        invalid.recv_frame(Instant::now() + Duration::from_secs(1)),
        Err(CdpError::Closed)
    );
    let mut no_time =
        PipeTransport::new(Vec::<u8>::new(), Cursor::new(Vec::<u8>::new())).with_poll_fd(0);
    assert_eq!(no_time.recv_frame(Instant::now()), Err(CdpError::Timeout));
}

#[test]
fn network_overflow_drops_oldest_network_event_when_no_other_event_can_be_evicted() {
    let fake = Fake {
        incoming: [
            event("Network.requestWillBeSent", 1),
            event("Network.loadingFinished", 2),
            event("Network.loadingFailed", 3),
            json!({"id":1,"result":{}}).to_string(),
        ]
        .into(),
        outgoing: vec![],
    };
    let mut client = CdpClient::with_event_limit(fake, 2);
    client
        .call("A", json!({}), Some("session"), Duration::from_secs(1))
        .unwrap();
    let kept = client.drain_events();
    assert_eq!(kept.len(), 2);
    assert_eq!(kept[0]["method"], "Network.loadingFinished");
    assert_eq!(kept[1]["method"], "Network.loadingFailed");
    assert_eq!(client.dropped_events(), 1);
}

#[test]
fn event_polling_stops_after_non_event_and_reports_bad_frames() {
    let fake = Fake {
        incoming: [
            event("Network.loadingFinished", 1),
            json!({"id":9,"result":{}}).to_string(),
        ]
        .into(),
        outgoing: vec![],
    };
    let mut client = CdpClient::new(fake);
    assert_eq!(client.poll_events(Duration::from_secs(1)).unwrap().len(), 1);
    let bad_json = Fake {
        incoming: ["not-json".into()].into(),
        outgoing: vec![],
    };
    assert!(matches!(
        CdpClient::new(bad_json).poll_events(Duration::from_secs(1)),
        Err(CdpError::Protocol(_))
    ));
    let broken = Fake {
        incoming: VecDeque::new(),
        outgoing: vec![],
    };
    let mut client = CdpClient::new(broken);
    assert!(client
        .poll_events(Duration::from_millis(1))
        .unwrap()
        .is_empty());
}
