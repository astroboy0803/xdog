use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    time::{Duration, Instant},
};

const DEFAULT_FRAME_LIMIT: usize = 16 * 1024 * 1024;
const DEFAULT_EVENT_LIMIT: usize = 8192;

#[derive(Debug, PartialEq, Eq)]
pub enum CdpError {
    Timeout,
    Closed,
    Protocol(String),
    Remote { code: i64, message: String },
    Transport(String),
}
impl std::fmt::Display for CdpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for CdpError {}

pub trait CdpTransport {
    fn send_frame(&mut self, frame: &str) -> Result<(), CdpError>;
    fn recv_frame(&mut self, deadline: Instant) -> Result<String, CdpError>;
}

pub struct PipeTransport<W, R> {
    writer: W,
    reader: R,
    frame_limit: usize,
    poll_fd: Option<i32>,
    pending: Vec<u8>,
}
impl<W: Write, R: Read> PipeTransport<W, R> {
    pub fn new(writer: W, reader: R) -> Self {
        Self {
            writer,
            reader,
            frame_limit: DEFAULT_FRAME_LIMIT,
            poll_fd: None,
            pending: Vec::new(),
        }
    }
    pub fn with_limits(writer: W, reader: R, frame_limit: usize) -> Self {
        Self {
            writer,
            reader,
            frame_limit,
            poll_fd: None,
            pending: Vec::new(),
        }
    }
    pub fn with_poll_fd(mut self, fd: i32) -> Self {
        self.poll_fd = Some(fd);
        self
    }
    fn readable(&self, deadline: Instant) -> Result<(), CdpError> {
        let Some(fd) = self.poll_fd else {
            return Ok(());
        };
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(CdpError::Timeout);
        }
        let millis = left.as_nanos().div_ceil(1_000_000).min(i32::MAX as u128) as i32;
        let mut pfd = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: pfd is a valid pointer to one initialized pollfd.
        let rc = unsafe { libc::poll(&mut pfd, 1, millis) };
        if rc == 0 {
            return Err(CdpError::Timeout);
        }
        if rc < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                return self.readable(deadline);
            }
            return Err(CdpError::Transport(e.to_string()));
        }
        if pfd.revents & (libc::POLLERR | libc::POLLNVAL) != 0 {
            return Err(CdpError::Closed);
        }
        Ok(())
    }
}
impl<W: Write, R: Read> CdpTransport for PipeTransport<W, R> {
    fn send_frame(&mut self, frame: &str) -> Result<(), CdpError> {
        if frame.as_bytes().contains(&0) || frame.len() > self.frame_limit {
            return Err(CdpError::Protocol("invalid or oversized frame".into()));
        }
        self.writer
            .write_all(frame.as_bytes())
            .map_err(|e| CdpError::Transport(e.to_string()))?;
        self.writer
            .write_all(&[0])
            .and_then(|_| self.writer.flush())
            .map_err(|e| CdpError::Transport(e.to_string()))
    }
    fn recv_frame(&mut self, deadline: Instant) -> Result<String, CdpError> {
        loop {
            if let Some(end) = self.pending.iter().position(|byte| *byte == 0) {
                if end > self.frame_limit {
                    self.pending.drain(..=end);
                    return Err(CdpError::Protocol("frame exceeds limit".into()));
                }
                let bytes: Vec<_> = self.pending.drain(..end).collect();
                self.pending.drain(..1);
                return String::from_utf8(bytes)
                    .map_err(|_| CdpError::Protocol("frame is not UTF-8".into()));
            }
            if self.pending.len() > self.frame_limit {
                self.pending.clear();
                return Err(CdpError::Protocol("frame exceeds limit".into()));
            }
            if Instant::now() >= deadline {
                return Err(CdpError::Timeout);
            }
            self.readable(deadline)?;
            let mut chunk = [0u8; 16_384];
            match self.reader.read(&mut chunk) {
                Ok(0) if self.pending.is_empty() => return Err(CdpError::Closed),
                Ok(0) => return Err(CdpError::Protocol("truncated frame".into())),
                Ok(count) => self.pending.extend_from_slice(&chunk[..count]),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => continue,
                Err(e) => return Err(CdpError::Transport(e.to_string())),
            }
        }
    }
}

pub struct CdpClient<T> {
    transport: T,
    next_id: u64,
    default_session_id: Option<String>,
    events: VecDeque<Value>,
    event_limit: usize,
    dropped_events: usize,
}
impl<T: CdpTransport> CdpClient<T> {
    pub fn new(transport: T) -> Self {
        Self::with_event_limit(transport, DEFAULT_EVENT_LIMIT)
    }
    pub fn with_event_limit(transport: T, event_limit: usize) -> Self {
        Self {
            transport,
            next_id: 1,
            default_session_id: None,
            events: VecDeque::new(),
            event_limit: event_limit.max(1),
            dropped_events: 0,
        }
    }
    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }
    pub fn attach_to_page(&mut self, timeout: Duration) -> Result<String, CdpError> {
        let targets = self.call("Target.getTargets", json!({}), None, timeout)?;
        let target_id = targets["targetInfos"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|target| target["type"] == "page")
            .and_then(|target| target["targetId"].as_str())
            .map(str::to_owned)
            .map(Ok)
            .unwrap_or_else(|| {
                self.call(
                    "Target.createTarget",
                    json!({"url":"about:blank"}),
                    None,
                    timeout,
                )?
                .get("targetId")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| CdpError::Protocol("Target.createTarget omitted targetId".into()))
            })?;
        let attached = self.call(
            "Target.attachToTarget",
            json!({"targetId":target_id,"flatten":true}),
            None,
            timeout,
        )?;
        let session_id = attached
            .get("sessionId")
            .and_then(Value::as_str)
            .ok_or_else(|| CdpError::Protocol("Target.attachToTarget omitted sessionId".into()))?
            .to_owned();
        self.default_session_id = Some(session_id.clone());
        Ok(session_id)
    }
    pub fn call(
        &mut self,
        method: &str,
        params: Value,
        session_id: Option<&str>,
        timeout: Duration,
    ) -> Result<Value, CdpError> {
        let id = self.next_id;
        self.next_id += 1;
        let mut request = json!({"id":id,"method":method,"params":params});
        if let Some(s) = session_id.or(self.default_session_id.as_deref()) {
            request["sessionId"] = json!(s);
        }
        self.transport.send_frame(&request.to_string())?;
        let deadline = Instant::now() + timeout;
        loop {
            let frame = self.transport.recv_frame(deadline)?;
            let value: Value =
                serde_json::from_str(&frame).map_err(|e| CdpError::Protocol(e.to_string()))?;
            if value.get("id").and_then(Value::as_u64) == Some(id) {
                if let Some(err) = value.get("error") {
                    return Err(CdpError::Remote {
                        code: err["code"].as_i64().unwrap_or_default(),
                        message: err["message"].as_str().unwrap_or("remote error").to_owned(),
                    });
                }
                return Ok(value.get("result").cloned().unwrap_or_else(|| json!({})));
            }
            if value.get("method").is_some() {
                self.push_event(value);
            }
        }
    }
    fn push_event(&mut self, event: Value) {
        if self.events.len() < self.event_limit {
            self.events.push_back(event);
            return;
        }
        let critical = event["method"]
            .as_str()
            .is_some_and(|m| m.starts_with("Network."));
        if critical {
            if let Some(index) = self.events.iter().position(|e| {
                !e["method"]
                    .as_str()
                    .is_some_and(|m| m.starts_with("Network."))
            }) {
                self.events.remove(index);
            } else {
                self.events.pop_front();
            }
            self.events.push_back(event);
        } else if let Some(index) = self.events.iter().position(|e| {
            !e["method"]
                .as_str()
                .is_some_and(|m| m.starts_with("Network."))
        }) {
            self.events.remove(index);
            self.events.push_back(event);
        }
        self.dropped_events += 1;
    }
    pub fn drain_events(&mut self) -> Vec<Value> {
        self.events.drain(..).collect()
    }
    pub fn dropped_events(&self) -> usize {
        self.dropped_events
    }
    pub fn poll_events(&mut self, timeout: Duration) -> Result<Vec<Value>, CdpError> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            match self.transport.recv_frame(deadline) {
                Ok(frame) => {
                    let value: Value = serde_json::from_str(&frame)
                        .map_err(|e| CdpError::Protocol(e.to_string()))?;
                    if value.get("method").is_some() {
                        self.push_event(value);
                    } else if !self.events.is_empty() {
                        break;
                    }
                }
                Err(CdpError::Timeout) => break,
                Err(e) => return Err(e),
            }
        }
        Ok(self.drain_events())
    }
}

#[cfg(test)]
mod test;
