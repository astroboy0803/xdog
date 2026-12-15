# xdog 系統架構

## 架構總覽

`xdog` 為單一純 Rust CLI 執行檔，透過 POSIX FD 3/4 管線（`--remote-debugging-pipe`）直接驅動 Google 官方原版 Chrome，不開任何常駐網路埠，亦不依賴任何第三方轉換代理站或瀏覽器自動化框架。

```mermaid
flowchart TD
    Caller["使用者 / AI Agent (CLI)"] --> CLI["src/cli (參數解析 / 錯誤碼 / MD與JSON輸出)"]
    CLI --> Lock["src/tools/file_lock + atomic_file (單實例鎖 / 0600 原子寫檔)"]
    CLI --> Chrome["src/chrome (啟動原版 Chrome + 隔離 Profile 0700)"]
    Chrome -->|"POSIX FD 3/4 NUL-framed"| CDP["src/cdp (同步 JSON-RPC + 高頻 Network 事件佇列)"]
    CLI --> XMod["src/x (URL 驗證 / Request Ledger / GraphQL 攔截 / Article DOM 混合 / 完整度帳本)"]
    XMod --> CDP
    CDP <--> Browser["Google 官方原版 Chrome (--headless=new / --xvfb / 視窗 login)"]
    Browser <-->|"HTTPS (真實原廠瀏覽器)"| XCom["x.com"]
```

## 模組劃分與責任邊界

| 模組 | 程式位置（P1 建立） | 主要 SDD | 核心責任 |
|---|---|---|---|
| `cdp` | `src/cdp/mod.rs` | [specs/cdp/spec.md](../../specs/cdp/spec.md) | 實作 `CdpTransport` trait、FD 3/4 `\0` 分隔幀編解碼、單調時鐘 deadline、高頻 `Network.*` 優先保留佇列與 `poll_events` |
| `chrome` | `src/chrome/mod.rs` | [specs/chrome/spec.md](../../specs/chrome/spec.md) | 偵測官方原版 Chrome（macOS / Linux ARM64 `.deb`）、建立與驗證 `0700` 隔離 Profile、管理子行程生命週期、支援 `login`（有頭或無頭 Linux 臨時 `127.0.0.1` `xvfb+noVNC`）與無頭模式 |
| `x` | `src/x/mod.rs` | [specs/x/spec.md](../../specs/x/spec.md) | X.com URL 白名單驗證、單一 Job 獨立 Request Ledger、GraphQL Network 攔截解析（一般推文／Note Tweet／Quote `depth=1`／雙向作者 Thread／展開連結與真實圖影 URL）、X Articles DOM＋GraphQL 混合解析（只認共同 ID 不盲配）、DOM 風控偵測與完整度帳本 |
| `cli` | `src/cli/mod.rs`、`src/main.rs`、`src/lib.rs` | [specs/cli/spec.md](../../specs/cli/spec.md) | `login`／`fetch`／`status` 子指令、Markdown／JSON 統一輸出（「來源＋標題＋完整內容」）、原子寫檔 `--out` 與穩定語意結束碼 |
| `tools` | `src/tools/file_lock.rs`、`src/tools/atomic_file.rs` | [file_lock](../../specs/tools/file_lock/spec.md)、[atomic_file](../../specs/tools/atomic_file/spec.md) | POSIX `flock` 單實例 Profile 鎖、`0600` 原子寫檔 |
| `bin`（P2） | `src/bin/coverage-run.rs`、`src/bin/coverage-gate.rs` | 待 P2 建立 | 逐檔 90% Line Coverage Gate 驗收工具 |

## 核心資料流：`xdog fetch <url>`

1. **前置檢查（零網路、零等待）**：
   - `x::normalize_url` 驗證並標準化 URL（僅允許 `x.com`／`twitter.com`／`mobile.x.com` 的 `/status/<id>` 或 `/i/article/<id>`；拒絕任意外部 URL 防 SSRF）。
   - `tools::file_lock` 取得 `<data_dir>/lock` 獨佔鎖，衝突立刻回傳 `LOCK_BUSY`（不排隊、不做 15 秒跨次等待）。
2. **啟動隔離 Chrome 與建立獨立 Request Ledger**：
   - `chrome` 啟動原版 Chrome（`--headless=new`、`--remote-debugging-pipe`、`--user-data-dir=<data_dir>/profile`）。
   - `cdp` 附加至新分頁 target，呼叫 `Page.enable` 與 `Network.enable`，為本次導覽建立獨立 `RequestLedger`（確保主文與 Quote `depth=1` 事件絕不混線）。
3. **導向、等待與 Network 優先擷取**：
   - 呼叫 `Page.navigate` 前往目標 X.com URL。
   - 追蹤 `Network.responseReceived` → `Network.loadingFinished` 後才呼叫 `Network.getResponseBody` 擷取 X GraphQL JSON（`TweetDetail`、`TweetResultByRestId`、Article 相關端點）。
   - 採「核心回應收齊 ＋ X API 相關請求短暫靜默 ＋ DOM 狀態檢查」確認載入完成，不依賴盲目固定 `sleep`。
4. **DOM 狀態檢查、Thread 展開、X Articles 混合與 Quote 補抓**：
   - DOM 偵測登入牆、CAPTCHA／Arkose 挑戰、HTTP 429 或帳號異常警告時，**立即終止 Chrome 並 fail-fast 回報錯誤碼**（絕不重試）。
   - **Thread 雙向串接**：由對話樹同時向上追前文與向下追後文，僅串接同一作者且同 `conversation_id` 的自回鏈；遇折疊展開控制項以非單語系特徵定位點擊展開，依三條件（分頁游標耗盡／作者串文結束／連續兩次捲動無新節點）自然結束，受全 job 預設 `50` 次防呆上限約束。
   - **X Articles 混合**：透過 DOM（`twitterArticleRichTextView`）讀取已排版之標題、段落、清單、程式碼與表格，搭配 GraphQL 以**共同穩定 ID** 關聯封面、原圖／影片真實 URL 與內嵌推文 ID；無法對齊的媒體列為 `unmatched_media` 並標示 `partial`，若版面未知則降級為 `unsupported_layout`。
   - **Quote `depth=1`**：若被引用推文本身是被截斷的長文或 X Article，建立獨立子導覽與新 `RequestLedger` 補抓 1 層（與主任務共享 URL 去重與總預算，絕不重設 50 次上限）。
5. **輸出與清理**：
   - 關閉管線、確保 Chrome 子行程回收、釋放 `flock`，輸出含「來源（URL）＋ 標題 ＋ 完整內容（圖影保留真實網址）」與完整度帳本的 Markdown 或 JSON。

## 安全與雙帳號隔離邊界

- **雙帳號隔離**：無頭 Linux 伺服器建議僅登入次要抓取帳號（獨立 `--data-dir`）；主力帳號留在本機，嚴禁跨機共用同一已登入 Profile。
- **零網路監聽面**：CDP 走匿名 POSIX pipe（FD 3/4），無任何 TCP port；無頭 Linux `xdog login` 的臨時 `xvfb+x11vnc+novnc` 嚴格綁定 `127.0.0.1` 並於登入結束立即終止。
- **與 `gchat` 及 Phase 2 演進**：維持獨立 SDD repo 避免探索期互相牽動；資料模型與 URL 來源完全解耦，Phase 2 僅需新增歷史記錄（書籤資料夾／Likes）網址清單擷取器即可直接串接。
