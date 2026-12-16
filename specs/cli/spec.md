# cli 規格

## 摘要

定義 `xdog` 的 Phase 1 命令列介面（`login`、`fetch`、`status`）、單實例 Profile 鎖定、統一 Markdown／JSON 輸出（「來源（URL）＋ 標題 ＋ 完整內容」與完整度帳本）、原子檔案落盤與穩定語意結束碼。`xdog` 為一次性執行工具，收到目標立即處理、抓完立即結束，不設跨次等待或排隊。

## 職責與邊界

本目標負責：

- 解析 CLI 子指令與旗標（依賴 [clap](../../dependencies/clap.md)）。
- 協調 [file_lock](../tools/file_lock/spec.md)（防同一 Profile 併發衝突）與 [atomic_file](../tools/atomic_file/spec.md)（`--out` 原子寫檔）。
- 呼叫 [chrome](../chrome/spec.md)、[cdp](../cdp/spec.md) 與 [x](../x/spec.md) 完成 `login`、`fetch` 與 `status`。
- 產出含「來源（URL）＋ 標題 ＋ 完整內容（圖影保留真實網址）」與完整度帳本的 Markdown／JSON，並映射穩定結束碼。

## 公開介面

| 子指令 | 參數與旗標 | 對應規格 |
|---|---|---|
| `xdog login` | `[--data-dir <dir>] [--chrome-bin <path>] [--xvfb]` | `CLI-01` |
| `xdog fetch <url>` | `[--format md\|json] [--out <path>] [--max-scrolls <n>] [--data-dir <dir>] [--chrome-bin <path>] [--xvfb] [--headed]` | `CLI-02`、`CLI-03` |
| `xdog status` | `[--format text\|json] [--data-dir <dir>] [--chrome-bin <path>]` | `CLI-04` |

## 行為規格

### CLI-01：`xdog login` 人工登入流程
- 取得 `<data_dir>/lock` 獨佔鎖並確保 `<data_dir>/profile` 存在且權限為 `0700`。
- macOS 開啟原版有頭 Chrome 導向 `https://x.com/i/flow/login`；無頭 Linux 伺服器啟動僅綁 `127.0.0.1` 的臨時 `xvfb+x11vnc+novnc` 並印出 SSH 隧道提示。
- 使用者關閉視窗或按下 `Ctrl+C` 時完整清理所有子行程，不輸出任何 Cookie 或憑證。

### CLI-02：`xdog fetch <url>` 即時抓取與輸出
- 先透過 `x::normalize_url` 驗證網址，無效立即以結束碼 `2` 退出（不碰鎖與 Chrome）。
- 取得 `<data_dir>/lock` 獨佔鎖（衝突立即以結束碼 `15` 回傳 `LOCK_BUSY`，不排隊）；不設跨次等待與 `throttle.json`。
- 預設啟動隔離無頭原版 Chrome 執行 `x::fetch_url`；`--headed` 使用原版有頭 Chrome，`--xvfb` 使用 Linux 虛擬顯示器且優先於 `--headed`。所有模式沿用隔離 Profile 與 CDP FD 3/4，完成後立刻關閉 Chrome 並釋放鎖。
- 預設 `--format md` 輸出包含「來源（URL）＋ 標題 ＋ 完整內容（圖影保留真實網址）」、可用時的 Quote 來源 URL 與物理缺塊原網址附註的精簡 Markdown；`--format json` 輸出完整 `XDocument` JSON（含完整度帳本）。
- 指定 `--out <path>` 時以 `atomic_file` 寫入目標檔案（`0600`），stdout 僅印簡短完成摘要。

### CLI-03：精簡穩定語意結束碼
- `completeness == Full` 或 `Partial`（已抓到主文）：回傳結束碼 `0`（不設 `--fail-on-partial` 旗標；缺項皆已於輸出內容與完整度帳本明示）。
- `completeness == Failed`（整篇抓不到主文）：結束碼 `11`。
- 錯誤對應穩定結束碼：
  - `2`：CLI 參數錯誤、`InvalidUrl` 或 `InvalidOption`
  - `12`：`AUTH_REQUIRED`（須使用者重跑 `xdog login`）
  - `13`：`CHALLENGE_DETECTED`（偵測到 CAPTCHA／安全驗證，立即停手）
  - `14`：`RATE_LIMITED`（HTTP 429／限流，立即停手）
  - `15`：`LOCK_BUSY`（另一 `xdog` 實例正在使用同一 Profile）
  - `1`：其他執行期／Chrome／CDP／I/O 錯誤
- CDP 類錯誤的 stderr 格式為 `EXECUTION_ERROR: <redacted-message>`；保留排查訊息，但認證欄位須先遮罩。

### CLI-04：`xdog status` 純離線狀態檢查
- 不發起任何網路連線、不啟動 Chrome 導向 `x.com`。
- 檢查並回報：Chrome 執行檔路徑與可用性、`<data_dir>/profile` 存在與權限（非 `0700` 發出警告）、以及「建議無頭伺服器使用獨立次要帳號且切勿跨機共用同一已登入 Profile」安全提示。

## 實作設計

- 程式位置：`src/cli/mod.rs`、`src/lib.rs`、`src/main.rs`（單元測試位於 `src/cli/test.rs` 與 `src/main/test.rs`）。
- 預設資料目錄：`~/.local/share/xdog/`（可由 `--data-dir` 或 `XDOG_DATA_DIR` 覆蓋，天然支援雙帳號隔離）。
- 測試接點：抽象 `FetchBackend` trait 供離線單元與整合測試注入。
