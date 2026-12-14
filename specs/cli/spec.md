# cli 規格

## 摘要

定義 `xdog` 的 Phase 1 命令列介面（`login`、`fetch`、`status`）、跨次請求節流閘門、精簡 Markdown／JSON 格式化輸出、原子檔案落盤與穩定語意結束碼。

## 職責與邊界

本目標負責：

- 解析 CLI 子指令與旗標（依賴 [clap](../../dependencies/clap.md)）。
- 協調 [file_lock](../tools/file_lock/spec.md) 與 [atomic_file](../tools/atomic_file/spec.md)，確保單實例鎖定與全域最小請求間隔（`--min-interval-secs`，預設 `15` 秒）。
- 呼叫 [chrome](../chrome/spec.md)、[cdp](../cdp/spec.md) 與 [x](../x/spec.md) 完成 `login`、`fetch` 與 `status`。
- 產出極省 Token 的 Markdown 或結構化 JSON，並將內部錯誤映射為穩定非零結束碼。

本目標不負責：

- 不實作 X GraphQL 解析與 DOM 狀態偵測（由 [x](../x/spec.md) 負責）。
- 不實作 Chrome 啟動參數細節（由 [chrome](../chrome/spec.md) 負責）。

## 使用情境

| 使用者或呼叫端 | 使用時機 | 要完成的結果 |
|---|---|---|
| 使用者 | 首次登入或憑證失效補登 | 執行 `xdog login`，親手在原版 Chrome 完成登入與 2FA |
| AI Agent / 使用者 | 抓指定 X.com 網址全文 | 執行 `xdog fetch <url> [--format md|json] [--out <path>]`，取得精簡全文與明確 `completeness` |
| 使用者 / 腳本 | 檢查本機環境健康度 | 執行 `xdog status`，純離線確認 Chrome、Profile 權限與節流狀態 |

## 依賴與前置條件

| 依賴或條件 | 用途 | 無法使用時的結果 |
|---|---|---|
| [clap](../../dependencies/clap.md) | 參數解析 | 結束碼 `2`（參數錯誤） |
| [chrome](../chrome/spec.md)、[cdp](../cdp/spec.md)、[x](../x/spec.md) | 瀏覽器驅動與 X 抓取 | 對應語意錯誤碼 |
| [file_lock](../tools/file_lock/spec.md)、[atomic_file](../tools/atomic_file/spec.md) | 單實例鎖與節流狀態原子寫入 | 鎖定衝突回傳 `LOCK_BUSY` |

## 引用方式

| 項目 | 內容 |
|---|---|
| 封裝形式 | 二進位執行檔 `xdog`（`src/main.rs` 呼叫 `crate::cli::run`） |
| 加入方式 | `cargo build --locked --release` |
| 引用方式 | 透過 shell 呼叫 `xdog <subcommand>`，範例見 [examples.md](examples.md) |

## 公開介面

### 子指令摘要

| 子指令 | 參數與旗標 | 對應規格 |
|---|---|---|
| `xdog login` | `[--data-dir <dir>] [--chrome-bin <path>] [--xvfb]` | `CLI-01` |
| `xdog fetch <url>` | `[--format md\|json] [--out <path>] [--max-scrolls <n>] [--min-interval-secs <n>] [--fail-on-partial] [--data-dir <dir>] [--chrome-bin <path>] [--xvfb]` | `CLI-02`、`CLI-03` |
| `xdog status` | `[--format text\|json] [--data-dir <dir>] [--chrome-bin <path>]` | `CLI-04` |

## 行為規格

### CLI-01：`xdog login` 人工登入流程
- 取得 `<data_dir>/lock` 獨佔鎖並確保 `<data_dir>/profile` 存在且權限為 `0700`。
- macOS 開啟原版有頭 Chrome 導向 `https://x.com/i/flow/login`；無頭 Linux 依 [chrome](../chrome/spec.md) 啟動僅綁 `127.0.0.1` 的臨時 `xvfb+x11vnc+novnc` 並印出 SSH 隧道連線提示。
- 使用者關閉視窗或按下 `Ctrl+C` 時完整清理所有子行程並退出，不輸出任何 Cookie 或憑證。

### CLI-02：`xdog fetch <url>` 抓取與節流閘門
- 先透過 `x::normalize_url` 驗證網址，無效立即以結束碼 `2` 退出（不碰鎖與 Chrome）。
- 取得 `<data_dir>/lock` 獨佔鎖；讀取 `<data_dir>/throttle.json` 檢查距上次抓取是否已滿 `--min-interval-secs`（預設 `15` 秒），未滿時等待剩餘秒數後再更新時間戳（原子寫入 `0600`）。
- 啟動隔離無頭原版 Chrome 執行 `x::fetch_url`，完成後立刻關閉 Chrome 並釋放鎖。
- 預設 `--format md` 輸出精簡 Markdown（含標題、來源 URL、`completeness` 摘要、主正文、Thread 段落、Quote 區塊、Article 內容、展開連結與媒體清單）；`--format json` 輸出完整 `XDocument` JSON。
- 指定 `--out <path>` 時以 `atomic_file` 寫入目標檔案（`0600`），stdout 僅印簡短完成摘要（不含全文與敏感資訊）。

### CLI-03：完整度與穩定語意結束碼
- `completeness == Full`：結束碼 `0`。
- `completeness == Partial`：預設結束碼 `0`（並於輸出明確標示 `completeness: partial` 與 `missing_reasons`）；若指定 `--fail-on-partial` 則回傳結束碼 `10`。
- `completeness == Failed`：回傳結束碼 `11`。
- 錯誤對應穩定結束碼：
  - `2`：CLI 參數錯誤或 `InvalidUrl`
  - `12`：`AUTH_REQUIRED`（須使用者重跑 `xdog login`）
  - `13`：`CHALLENGE_DETECTED`（偵測到 CAPTCHA／安全驗證，立即停手）
  - `14`：`RATE_LIMITED`（HTTP 429／限流，立即停手）
  - `15`：`LOCK_BUSY`（另一 `xdog` 實例正在使用同一 Profile）
  - `1`：其他執行期／Chrome／CDP／I/O 錯誤

### CLI-04：`xdog status` 純離線狀態檢查
- 不發起任何網路連線、不啟動 Chrome 導向 `x.com`。
- 檢查並回報：Chrome 執行檔路徑與可用性、`<data_dir>/profile` 存在與權限（若非 `0700` 發出警告）、距離上次抓取秒數與剩餘冷卻秒數、以及「切勿雙機共用同一個已登入 Profile」安全提示。

## 錯誤與失敗行為

| 情境 | 穩定錯誤或結果 | 必要資料 | 副作用與禁止行為 |
|---|---|---|---|
| 並行執行兩個 `xdog fetch` 使用同 Profile | 結束碼 `15`（`LOCK_BUSY`） | 鎖定提示 | 不強行啟動第二個 Chrome |
| 任何錯誤輸出 | stderr 精簡結構化訊息 | 錯誤碼與安全原因 | 嚴禁印出 Cookie、Token 或完整原始 Profile 檔案 |

## 實作設計

### 實作位置與執行平台

| 項目 | 內容 |
|---|---|
| 程式位置 | `src/cli/mod.rs`、`src/lib.rs`、`src/main.rs`（單元測試位於 `src/cli/test.rs` 與 `src/main/test.rs`） |
| 執行平台與必要能力 | Rust 2021 edition；macOS ARM64 與 Linux ARM64／x86_64 |
| 預設資料目錄 | `~/.local/share/xdog/`（可由 `--data-dir` 或 `XDOG_DATA_DIR` 覆蓋） |

### 測試接點

| 要控制的條件 | 接點或替代介面 | 正式環境限制 |
|---|---|---|
| Chrome／CDP／X 執行後端 | 抽象 `FetchBackend` trait 供離線單元與整合測試注入 | 正式環境僅使用真實 `chrome`＋`cdp`＋`x` 管線 |
| 檔案系統與時鐘 | 暫存 `data_dir` 與可注入 `Clock` | 正式環境使用真實路徑與系統時鐘 |
