# cdp 規格

## 摘要

提供原廠 Chrome DevTools Protocol（CDP）的同步 JSON-RPC 傳輸抽象（`CdpTransport` trait）與基於 `--remote-debugging-pipe`（POSIX FD 3/4 `\0` 分隔幀）的實作，並針對 X.com 高頻網路事件設計有上限事件佇列與即時讀取機制，讓上層模組以零 TCP 埠、零非同步執行期與原版 Chrome 溝通，並可在離線測試中注入假管線。

## 職責與邊界

本目標負責：

- 定義 `CdpTransport` trait（送出 JSON-RPC 請求、讀取並分派回應與事件）。
- 實作 `\0`（NUL）分隔的 JSON-RPC 幀編碼與解碼，受單調時鐘（`Instant`）deadline 與 `libc::poll` 控制避免阻塞死鎖。
- 接收端以 16 KiB 區塊讀取並在 transport 保存未完成資料；逾時後保留半幀供下次呼叫續讀，完整幀先從緩衝切出且不丟棄同批後續幀。
- 管理單調遞增 `id`、選用 `sessionId`、將高頻抵達的 CDP 事件（特別是 `Network.responseReceived`、`Network.loadingFinished`、`Network.loadingFailed`）收集入有上限佇列供上層即時查閱與擷取回應體。
- 從 Browser-level pipe 呼叫 `Target.getTargets`／必要時 `Target.createTarget`，以 `Target.attachToTarget(flatten=true)` 建立 page session；綁定後未明確指定 session 的 page 指令自動帶入該 `sessionId`。

本目標不負責：

- 不負責啟動或終止 Chrome 子行程（由 [chrome](../chrome/spec.md) 負責）。
- 不負責 X.com GraphQL 解析或 DOM 狀態判斷（由 [x](../x/spec.md) 負責）。

## 使用情境

| 使用者或呼叫端 | 使用時機 | 要完成的結果 |
|---|---|---|
| `x` 模組 | 啟用 `Network.enable`、導向頁面、攔截 GraphQL 回應並呼叫 `Network.getResponseBody` | 透過 `CdpClient::call` 送出指令，並透過 `drain_events`／`poll_event` 即時處理高頻網路事件 |
| 離線單元／整合測試 | 離線測試 `x` 與 `cli` | 注入記憶體假 `CdpTransport`，完全不啟動真實 Chrome |

## 依賴與前置條件

| 依賴或條件 | 用途 | 無法使用時的結果 |
|---|---|---|
| [serde / serde_json](../../dependencies/serde.md) | 編解碼 CDP JSON-RPC 請求、回應與事件 | 無效 JSON 回傳 `CdpError::Protocol` |
| [libc](../../dependencies/libc.md) | 非阻塞 FD 與 `poll` deadline 控制 | 逾時回傳 `CdpError::Timeout` |
| [Google Chrome](../../dependencies/chrome.md) `--remote-debugging-pipe` | 實際執行時透過 FD 3/4 交換 `\0` 分隔 JSON | 管線提前關閉回傳 `CdpError::Closed` |

## 引用方式

| 項目 | 內容 |
|---|---|
| 封裝形式 | 內部 Rust 模組 `crate::cdp` |
| 加入方式 | 於 `src/lib.rs` 匯出 |
| 引用方式 | 建立 `PipeTransport::new(writer, reader)` 與 `CdpClient::new(transport)`，範例見 [examples.md](examples.md) |

## 公開介面

### 公開項目摘要

| 名稱 | 類型 | 用途 | 對應規格 | 必要內部流程 |
|---|---|---|---|---|
| `CdpTransport` | Trait | 抽象「送出一幀 JSON 字串／帶 deadline 讀回一幀 JSON 字串」 | `CDP-01` | 無 |
| `PipeTransport<W, R>` | 結構 | 以 `\0` 分隔讀寫任意 `Write`/`BufRead`（對應 FD 3/4） | `CDP-01` | NUL 幀讀寫與單幀上限 |
| `CdpClient<T>` | 結構 | 發送 CDP 指令、匹配 `id`、緩衝高頻事件並提供主動輪詢事件 | `CDP-02`、`CDP-03`、`CDP-04` | 事件緩衝與回應配對 |
| `CdpClient::attach_to_page` | 函式 | 從 Browser-level CDP 找到或建立 page target 並綁定 flattened session | `CDP-05` | Target 列舉／建立、attach 與預設 session |

## 行為規格

### CDP-01：NUL 分隔幀編解碼與單幀上限
- `send_frame` 檢查字串不含 `\0` 且未超過單幀上限（預設 16 MiB，超過或含 `\0` 回傳 `CdpError::Protocol`），寫入位元組並附加單一 `\0` 後 `flush()`。
- `recv_frame` 先檢查持久 `pending` 緩衝是否已有 `\0`，否則等待 readable 後以 16 KiB 區塊讀取；完整幀剝除尾端 `\0` 並驗證 UTF-8。逾時回傳 `CdpError::Timeout` 並保留半幀；0 位元組 EOF 回傳 `CdpError::Closed`；半幀 EOF 或超限回傳 `CdpError::Protocol`。

### CDP-02：CDP 指令呼叫與高頻事件緩衝
- 呼叫 `call(method, params, session_id, timeout)` 時產生遞增正整數 `id` 並送出請求。
- 等待相符 `id` 期間，若收到含 `method` 的 CDP 事件，存入有上限的內部事件佇列（預設 8,192 筆；滿時優先保留 `Network.*` 關鍵事件並丟棄最舊非關鍵事件，同時遞增 `dropped_events` 計數）。
- 收到相符 `id` 時：含 `error` 回傳 `CdpError::Remote { code, message }`；含 `result` 回傳該 `Value`（缺 `result` 視為 `{}`）。

### CDP-03：取出緩衝事件與溢位診斷
- 呼叫 `drain_events()` 依接收順序回傳並清空內部事件佇列；提供 `dropped_events()` 供上層判斷是否因溢位可能遺漏事件（必要時將完整度降為 `partial`）。

### CDP-04：事件驅動輪詢（供 Network 攔截視窗使用）
- 提供 `poll_events(timeout)`，在不送出新 CDP 指令的情況下，於 `timeout` 內讀取抵達的網路事件並回傳，讓 `x` 模組在頁面載入與捲動視窗中能即時收到 `Network.loadingFinished` 並呼叫 `Network.getResponseBody`。

### CDP-05：Browser-level pipe 附加 page session
- 啟動後先以不帶 `sessionId` 的 Browser-level `Target.getTargets` 尋找 `type == "page"` 的 target；找不到時以 `Target.createTarget({"url":"about:blank"})` 建立頁面。
- 以 `Target.attachToTarget({"targetId":...,"flatten":true})` 附加並保存回傳的 `sessionId`。後續 `call(..., None, ...)` 自動帶入此預設 session，顯式 session 則優先；尚未綁定時維持不帶 session 的離線相容行為。
- Target bootstrap 指令維持 Browser-level，不帶 page session。

## 錯誤與失敗行為

| 情境 | 穩定錯誤或結果 | 必要資料 | 副作用與禁止行為 |
|---|---|---|---|
| Chrome 回傳 CDP 錯誤 | `CdpError::Remote { code, message }` | 錯誤碼與訊息 | 不 panic，不印敏感 header |
| 管線中斷或 EOF | `CdpError::Closed` | 無 | 保留已緩衝事件供診斷 |
| 幀格式無效、含 NUL 或超限 | `CdpError::Protocol(String)` | 解析原因 | 不送出殘缺幀 |
| 超過單調時鐘 deadline | `CdpError::Timeout` | 無 | 不無限阻塞 |

## 實作設計

### 實作位置與執行平台

| 項目 | 內容 |
|---|---|
| 程式位置 | `src/cdp/mod.rs`（單元測試位於 `src/cdp/test.rs`） |
| 執行平台與必要能力 | Rust 2021 edition；macOS ARM64 與 Linux ARM64／x86_64 |

### 測試接點

| 要控制的條件 | 接點或替代介面 | 正式環境限制 |
|---|---|---|
| 真實 Chrome FD 3/4 管線 | `CdpTransport` trait 與 `PipeTransport<Cursor/Vec>`、合成 UnixStream | 正式環境僅以真實 Chrome FD 3/4 注入 |
