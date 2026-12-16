# cdp 測試規格

## 驗收原則

- 遵循 [SDD 規範](../../standards/sdd/standard.md) 與 [專案測試要求](../../standards/project/testing.md)。
- 全部案例以記憶體管線或合成 UnixStream 離線執行，不啟動 Chrome。

## 測試範圍：NUL 幀編解碼、高頻 Network 事件緩衝、target session 與 deadline 控制

### CDP-T01：NUL 分隔幀送出、讀取、EOF 與拒絕內嵌 NUL
對應規格：[spec.md](spec.md) `CDP-01`
- **Given**：記憶體緩衝區建構的 `PipeTransport`。
- **When**：送出合法幀與含 `\0` 非法幀，並讀取至 EOF 與半幀截斷。
- **Then**：合法幀正確附加與剝除 `\0`；含 `\0` 回 `Protocol` 且未寫入；EOF 回 `Closed`；半幀回 `Protocol`。

### CDP-T02：呼叫指令期間緩衝高頻 Network 事件與正確配對回應／遠端錯誤
對應規格：[spec.md](spec.md) `CDP-02`、`CDP-03`
- **Given**：假 `CdpTransport` 預先排入多筆 `Network.responseReceived`／`Network.loadingFinished` 事件、1 筆成功結果與 1 筆遠端錯誤。
- **When**：執行兩次 `call` 後呼叫 `drain_events()`。
- **Then**：回應與遠端錯誤精準配對，事件依序全數取回並清空佇列。

### CDP-T03：事件佇列溢位時優先保留 `Network.*` 並記錄 `dropped_events`
對應規格：[spec.md](spec.md) `CDP-02`、`CDP-03`
- **Given**：設定小容量佇列（例如 4 筆），排入多筆非關鍵事件（如 `Runtime.consoleAPICalled`）與 `Network.loadingFinished`。
- **When**：讀取事件至超過容量上限。
- **Then**：`Network.loadingFinished` 被優先保留，`dropped_events() > 0`。

### CDP-T04：`poll_events` 於視窗內收取非同步事件且不阻塞逾時
對應規格：[spec.md](spec.md) `CDP-04`
- **Given**：合成 UnixStream 或假 `CdpTransport` 送入 2 筆事件後靜默。
- **When**：呼叫 `poll_events(short_timeout)`。
- **Then**：取回 2 筆事件並在 deadline 到期後乾淨返回，不阻塞。

### CDP-T05：Browser-level pipe 找到或建立 page 並綁定預設 session
對應規格：[spec.md](spec.md) `CDP-05`
- **Given**：假 `CdpTransport` 分別回傳既有 page target，或只有非 page target 並可建立新頁面。
- **When**：呼叫 `attach_to_page` 後送出 `Page.enable`。
- **Then**：Target bootstrap 不帶 session；沒有 page 時先建立 `about:blank`；attach 使用 `flatten=true`；後續 page 指令帶上回傳 session，未綁定的既有離線呼叫仍不帶 session。

### CDP-T06：接收半幀逾時後保留緩衝並續讀完整幀
對應規格：[spec.md](spec.md) `CDP-01`
- **Given**：合成 UnixStream 先送出一個未含 NUL 的部分 JSON 幀，接收端使用非阻塞 FD 與短 deadline。
- **When**：第一次 `recv_frame` 逾時後再送入幀尾與 NUL，並再次呼叫 `recv_frame`。
- **Then**：第一次回傳 `Timeout` 且保留已讀位元組；第二次無錯位地回傳完整 JSON 幀。

## 測試實作

### 案例追溯（P1 實作後同步實際測試名稱）

| 案例 ID | 預定測試位置（P1 建立） | 測試類型 | 執行類別 | 前置資料與失敗控制 | 實際呼叫 | 結果與副作用檢查 | 測試後清理 |
|---|---|---|---|---|---|---|---|
| CDP-T01 | `src/cdp/test.rs`／`cdp::test::pipe_transport_nul_framing_eof_and_limits` | 單元 | 預設 | 記憶體 `Vec`/`Cursor` | `send_frame`, `recv_frame` | 幀邊界、EOF、超限與非法 NUL 正確 | 無 |
| CDP-T02 | `src/cdp/test.rs`／`cdp::test::client_buffers_network_events_and_matches_responses` | 單元 | 預設 | 假 `CdpTransport` | `call`, `drain_events` | 成功／錯誤配對與事件順序正確 | 無 |
| CDP-T03 | `src/cdp/test.rs`／`cdp::test::event_queue_overflow_prioritizes_network_events` | 單元 | 預設 | 小容量佇列混合事件 | `drain_events`, `dropped_events` | 優先保留 Network 事件且計數正確 | 無 |
| CDP-T04 | `src/cdp/test.rs`／`cdp::test::poll_events_respects_deadline` | 單元 | 預設 | 合成 UnixStream | `poll_events` | 準時返回不死鎖 | 離開 scope 關閉 |
| CDP-T05 | `src/cdp/test.rs`／`cdp::test::attach_to_page_uses_existing_target_and_binds_default_session`、`cdp::test::attach_to_page_creates_target_when_browser_has_no_page`、`cdp::test::attach_to_page_reports_missing_target_and_session_identifiers` | 單元 | 預設 | 合成 target JSON 與假 transport | `attach_to_page`, `call` | 找到／建立頁面、Browser-level bootstrap 與 page session 綁定正確；必要識別欄位缺漏會回報 Protocol 錯誤 | 無 |
| CDP-T06 | `src/cdp/test.rs`／`cdp::test::pipe_transport_preserves_partial_frame_across_deadline` | 單元 | 預設 | 合成 UnixStream、非阻塞 reader | `recv_frame` | deadline timeout 後保留半幀，續讀可完整解碼 | 離開 scope 關閉 |

P2 邊界案例：`cdp::test::pipe_rejects_oversized_invalid_utf8_and_transport_failures`、`cdp::test::poll_errors_close_invalid_pipe_and_zero_deadline_times_out`、`cdp::test::network_overflow_drops_oldest_network_event_when_no_other_event_can_be_evicted` 與 `cdp::test::event_polling_stops_after_non_event_and_reports_bad_frames` 分別驗證錯誤輸入、poll 失敗及佇列無可淘汰項目等離線路徑。
