# xdog 系統架構

## 架構總覽

`xdog` 為單一純 Rust CLI 執行檔，透過 POSIX FD 3/4 管線（`--remote-debugging-pipe`）直接驅動 Google 官方原版 Chrome，不開任何常駐網路埠，亦不依賴任何第三方轉換代理站或瀏覽器自動化框架。

```mermaid
flowchart TD
    Caller["使用者 / AI Agent (CLI)"] --> CLI["src/cli (參數解析 / 錯誤碼 / MD與JSON輸出)"]
    CLI --> Lock["src/tools/file_lock + atomic_file (單實例鎖 / 最小間隔節流)"]
    CLI --> Chrome["src/chrome (啟動原版 Chrome + 隔離 Profile 0700)"]
    Chrome -->|"POSIX FD 3/4 NUL-framed"| CDP["src/cdp (同步 JSON-RPC + 高頻 Network 事件佇列)"]
    CLI --> XMod["src/x (URL 驗證 / Network 攔截解析 / DOM 狀態偵測 / 完整度判定)"]
    XMod --> CDP
    CDP <--> Browser["Google 官方原版 Chrome (--headless=new / --xvfb / 視窗 login)"]
    Browser <-->|"HTTPS (真實原廠瀏覽器)"| XCom["x.com"]
```

## 模組劃分與責任邊界

| 模組 | 程式位置（P1 建立） | 主要 SDD | 核心責任 |
|---|---|---|---|
| `cdp` | `src/cdp/mod.rs` | [specs/cdp/spec.md](../../specs/cdp/spec.md) | 實作 `CdpTransport` trait、FD 3/4 `\0` 分隔幀編解碼、單調時鐘 deadline、高頻 `Network` 事件緩衝與 `Network.getResponseBody` 安全擷取 |
| `chrome` | `src/chrome/mod.rs` | [specs/chrome/spec.md](../../specs/chrome/spec.md) | 偵測官方原版 Chrome（macOS / Linux ARM64 `.deb`）、檢查與建立 `0700` 隔離 Profile、管理子行程生命週期、支援 `login`（有頭或 Linux 臨時 `127.0.0.1` `xvfb+noVNC`）與無頭模式 |
| `x` | `src/x/mod.rs` | [specs/x/spec.md](../../specs/x/spec.md) | X.com URL 白名單驗證、CDP Network 攔截解析（一般推文／Note Tweet／X Articles／Quote／作者 Thread／展開連結與媒體）、DOM 風控與狀態偵測、5 條防鎖號硬規則執行、輸出 `completeness`（`full`/`partial`/`failed`） |
| `cli` | `src/cli/mod.rs`、`src/main.rs`、`src/lib.rs` | [specs/cli/spec.md](../../specs/cli/spec.md) | `login`／`fetch`／`status` 子指令、跨次節流閘門協調、Markdown／JSON 格式化、原子寫檔 `--out` 與穩定語意結束碼 |
| `tools` | `src/tools/file_lock.rs`、`src/tools/atomic_file.rs` | [file_lock](../../specs/tools/file_lock/spec.md)、[atomic_file](../../specs/tools/atomic_file/spec.md) | POSIX `flock` 單實例 Profile 鎖、`0600` 原子寫檔（節流狀態檔與匯出檔） |
| `bin`（P2） | `src/bin/coverage-run.rs`、`src/bin/coverage-gate.rs` | 待 P2 建立 | 逐檔 90% Line Coverage Gate 驗收工具 |

## 核心資料流：`xdog fetch <url>`

1. **前置檢查（零網路）**：
   - `x::normalize_url` 驗證並標準化 URL（僅允許 `x.com` / `twitter.com` / `mobile.x.com` 的 `/status/<id>` 或 `/i/article/<id>`；拒絕任意外部 URL 防 SSRF）。
   - `tools::file_lock` 取得 `<data_dir>/lock` 獨佔鎖，確保同一 Profile 絕無併發實例。
   - 讀取 `<data_dir>/throttle.json`，若距上次抓取未滿 `--min-interval-secs`（預設 15 秒），依模式等待至冷卻結束或回報剩餘冷卻秒數，並於放行前原子更新時間戳。
2. **啟動隔離 Chrome 與開啟 Network 監聽**：
   - `chrome` 啟動原版 Chrome（`--headless=new`、`--remote-debugging-pipe`、`--user-data-dir=<data_dir>/profile`）。
   - `cdp` 附加至新分頁 target，呼叫 `Page.enable` 與 `Network.enable`。
3. **導向與 Network 優先擷取**：
   - 呼叫 `Page.navigate` 前往目標 X.com URL。
   - 持續收集 `Network.responseReceived` 與 `Network.loadingFinished` 事件，針對 X GraphQL 回應（`TweetDetail`、`TweetResultByRestId`、Article 相關端點）即時呼叫 `Network.getResponseBody` 取得原始 JSON（防 Chrome 回收緩衝），並過濾掉任何標頭／Cookie 資訊。
4. **DOM 狀態交叉偵測與安全邊界**：
   - 透過 `Runtime.evaluate` 檢查頁面狀態：若出現登入牆、CAPTCHA／Arkose 挑戰、HTTP 429 錯誤提示或帳號鎖定警告，**立即終止 Chrome 並 fail-fast 回傳對應錯誤碼**（絕不自動重試）。
   - 若偵測為多篇作者 Thread 且未達 `--max-scrolls`（預設 5），以自然隨機延遲（jitter）低速捲動並持續攔截新增 GraphQL 回應；達到上限或無新增作者貼文即停止。
   - 若為 X Article 且 GraphQL payload 缺少正文區塊，以唯讀 DOM 擷取文章可見正文作為兜底，並於 `completeness` 記錄來源與狀態。
5. **完整性判定與清理**：
   - 彙整 `XDocument`（含 `completeness`: `full` / `partial` / `failed`、逐項欄位狀態與 `missing_reasons[]`）。
   - 關閉管線並確保 Chrome 子行程完整退出、釋放 `flock`，再輸出精簡 Markdown 或 JSON（絕不含 Cookie／憑證）。

## 安全與信任邊界

- **憑證隔離**：使用者於 `xdog login` 親手登入，憑證僅留存於 `<data_dir>/profile`（`0700`）；程式永不讀取使用者主力 Chrome／Safari Profile，亦不解析或輸出 `auth_token`／`ct0`。
- **零網路監聽面**：CDP 走匿名 POSIX pipe（FD 3/4），無任何 TCP port 監聽；Linux `xdog login` 的臨時 `xvfb+x11vnc+novnc` 嚴格綁定 `127.0.0.1` 並於登入結束時立刻終止。
- **OCI 機房 IP 風險控管**：macOS 本機住宅 IP 風險顯著低於 OCI 機房 IP；嚴禁將同一份已登入 Profile 同時跨兩地 IP 使用。初期 P3 先於 macOS 本機住宅 IP 驗證，P4 上 OCI 時須另行評估隔離帳號與低頻使用紀律。

## 與主題一 `gchat` 及 Phase 2 的演進關係

- **與 `gchat`**：目前採獨立 SDD repo 避免探索期互相牽動；待 `xdog` 的高頻 `Network` 事件派送於 Phase 1 驗證穩定後，再評估將通用的 `cdp`（FD 3/4 pipe）與 `chrome`（原版啟動器）抽成共用 Rust crate。
- **與 Phase 2（歷史記錄書籤／Likes）**：`src/x` 將解析資料模型與「網址來源」完全解耦；未來 Phase 2 僅需新增歷史記錄頁面攔截器（`Bookmarks` / `BookmarkFolders` / `Likes`）產出 URL 清單與原生 `folder_id/name`，即可直接餵入 Phase 1 的 `fetch` 管線。
