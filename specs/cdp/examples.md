# cdp 使用範例

> 範例僅供理解模組呼叫方式，正式契約以 [spec.md](spec.md) 為準。

```rust
let transport = xdog::cdp::PipeTransport::new(writer, reader);
let mut client = xdog::cdp::CdpClient::new(transport);
client.call("Network.enable", serde_json::json!({}), Some(&session_id), timeout)?;
let events = client.poll_events(std::time::Duration::from_millis(500))?;
```
