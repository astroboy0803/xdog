# chrome 規格

## 摘要

負責偵測 Google 官方原版 Chrome 執行檔（macOS 與 Linux ARM64／x86_64）、建立與驗證權限 `0700` 的隔離專用 `--user-data-dir`、以 `--remote-debugging-pipe`（POSIX FD 3/4）啟動無頭或有頭子行程，並於結束或錯誤時確保子行程完整清理不留孤兒程序。

## 職責與邊界

本目標負責：

- 依明確優先順序解析官方原版 Chrome 執行檔（CLI `--chrome-bin` → 環境變數 `XDOG_CHROME_BIN` → 系統標準安裝路徑），不依賴 Playwright／Patchright 下載之瀏覽器。
- 建立與檢查獨立 `--user-data-dir`（權限強制 `0700`），嚴禁指向使用者日常主力 Chrome／Safari Profile。
- 透過 POSIX `pipe`＋`dup2` 掛接 FD 3（寫入 Chrome）與 FD 4（從 Chrome 讀取），啟動 `--remote-debugging-pipe`（零 TCP 埠）。
- 支援日常 `--headless=new`、Linux 選用 `--xvfb`，以及 `xdog login` 的有頭視窗（macOS）或僅綁 `127.0.0.1` 的臨時 `xvfb+x11vnc+novnc`（Linux）。
- 確保 `Drop` 或顯式關閉時先關閉管線、等待正常退出，逾時則依序送出 `SIGTERM`／`SIGKILL` 並 `waitpid` 回收。

本目標不負責：

- 不解析 CDP JSON-RPC 協議內容（由 [cdp](../cdp/spec.md) 負責）。
- 不含 X.com 任何頁面邏輯（由 [x](../x/spec.md) 負責）。

## 公開介面

### 公開項目摘要

| 名稱 | 類型 | 用途 | 對應規格 | 必要內部流程 |
|---|---|---|---|---|
| `ChromeConfig` | 結構 | 指定執行檔路徑、隔離 Profile 路徑、模式（Headless / Xvfb / Login） | `CHR-01`、`CHR-02` | Profile 權限檢查 |
| `ChromeProcess` | 結構 | 管理原版 Chrome 子行程與 FD 3/4 管線生命週期 | `CHR-03`、`CHR-04` | FD 掛接與安全回收 |
| `resolve_chrome_binary` | 函式 | 解析官方原版 Chrome 路徑 | `CHR-01` | 跨平台路徑偵測 |
| `prepare_profile_dir` | 函式 | 建立並驗證 `0700` 隔離 Profile 目錄 | `CHR-02` | 拒絕主力 Profile 與寬鬆權限 |
| `spawn_chrome` | 函式 | 啟動原版 Chrome 並回傳 `ChromeProcess` | `CHR-03` | POSIX pipe＋`dup2` FD 3/4 |

## 行為規格

### CHR-01：官方原版 Chrome 路徑解析
- 優先順序：顯式 `--chrome-bin` → `XDOG_CHROME_BIN` → macOS `/Applications/Google Chrome.app/Contents/MacOS/Google Chrome` → Linux `google-chrome-stable`／`google-chrome`（官方 ARM64/x86_64 `.deb` 安裝路徑）。
- 若所有候選皆不存在或不可執行，回傳 `ChromeError::BinaryNotFound` 並附官方安裝提示。

### CHR-02：隔離 Profile 建立與安全檢查（`X-SAFE-02` 基礎）
- 若目標 `<data_dir>/profile` 不存在則以 `0700` 建立；若已存在且權限過寬（非 `0700`），自動收緊或依模式回傳權限警告。
- 拒絕將系統預設主力 Chrome Profile 路徑（如 macOS `~/Library/Application Support/Google/Chrome`、Linux `~/.config/google-chrome`）傳入 `--user-data-dir`，回傳 `ChromeError::UnsafeProfilePath`。

### CHR-03：以 `--remote-debugging-pipe` 啟動（零 TCP 埠）
- 強制帶入 `--remote-debugging-pipe`、`--user-data-dir=<isolated>`、`--no-first-run`、`--no-default-browser-check`、`--disable-sync`。
- 嚴禁帶入 `--remote-debugging-port`。
- 日常抓取預設附加 `--headless=new`；若指定 `--xvfb` 則改由 `xvfb-run` 包裝有頭執行。

### CHR-04：子行程安全回收
- `ChromeProcess::shutdown()` 與 `Drop` 必關閉 FD 3/4 管線並等待 Chrome 於寬限時間內退出；逾時送出 `SIGTERM`，再逾時送出 `SIGKILL` 並 `waitpid`，確保不留殭屍或孤兒 Chrome 行程。

## 錯誤與失敗行為

| 情境 | 穩定錯誤或結果 | 必要資料 | 副作用與禁止行為 |
|---|---|---|---|
| 找不到官方 Chrome | `ChromeError::BinaryNotFound` | 搜尋過的路徑 | 不自動下載第三方瀏覽器 |
| 傳入主力 Chrome Profile | `ChromeError::UnsafeProfilePath` | 安全拒絕原因 | 不啟動 Chrome |
| 子行程啟動失敗 | `ChromeError::Spawn(io::Error)` | 原始 I/O 錯誤 | 關閉已開啟之暫時 FD |

## 實作設計

### 實作位置與執行平台

| 項目 | 內容 |
|---|---|
| 程式位置 | `src/chrome/mod.rs`（單元測試位於 `src/chrome/test.rs`） |
| 執行平台與必要能力 | Rust 2021 edition；macOS ARM64 與 Linux ARM64／x86_64 |

### 測試接點

| 要控制的條件 | 接點或替代介面 | 正式環境限制 |
|---|---|---|
| Chrome 執行檔與啟動參數 | 測試使用假執行腳本／參數建構函式純測試，不啟動真實 Chrome | 正式環境僅執行官方原版 Chrome |
