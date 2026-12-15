# Google Chrome（官方原版）

## 基本資訊

| 項目 | 內容 |
|---|---|
| 類別 | 外部瀏覽器引擎 |
| 精確版本與來源 | macOS 本機實測 `Google Chrome 159.0.8154.59`（`/Applications/Google Chrome.app/Contents/MacOS/Google Chrome`）；Linux ARM64 官方 `.deb`（`https://dl.google.com/linux/direct/google-chrome-stable_current_arm64.deb`），無頭 Linux 實機版本待 P4 查證 |
| 用途 | 提供原廠 TLS／HTTP3／JS 執行環境與 Chrome DevTools Protocol（CDP）管線通道，供 `xdog` 以 `Network.enable` 攔截 `x.com` 原生回應並維持隔離專用 Profile 登入態 |
| 查證方式與日期 | `2026-12-14`；官方文件與本機查核（`--remote-debugging-pipe` 與 `x.com` 實機端到端行為待 P3／P4 顯式測試驗證） |

### 官方文件

- Chrome 跨平台安裝（含 Linux ARM64 `.deb`）：`https://support.google.com/chrome/answer/95346`
- Chrome 136+ Remote Debugging 安全限制（獨立 `--user-data-dir`）：`https://developer.chrome.com/blog/remote-debugging-port`
- Chrome DevTools Protocol（CDP）參考文件（含 `Network.enable`、`Network.getResponseBody`、`Runtime.evaluate`）：`https://chromedevtools.github.io/devtools-protocol/tot/`

### 已核對契約與限制

- **`--remote-debugging-pipe`**：不開啟任何 TCP 監聽埠（如 `9222`），改以子行程檔案描述符 **FD 3（寫入 Chrome）** 與 **FD 4（從 Chrome 讀取）** 交換以 NUL 字元（`\0`）分隔的 JSON-RPC 訊息。
- **獨立 `--user-data-dir` 必要條件**：Chrome 136 起限制對預設資料目錄啟用遠端除錯；`xdog` 一律強制傳入獨立專用目錄（權限 `0700`），絕不讀取使用者日常主力 Chrome／Safari Profile。
- **`Network.getResponseBody` 緩衝時效**：Chrome 對回應體有記憶體上限，收到 `Network.loadingFinished` 後須盡速擷取感興趣的 X GraphQL 回應，避免回應體被瀏覽器回收。
- **無頭與虛擬有頭**：日常支援 `--headless=new`；若 Linux 無頭環境遇驗證挑戰，可切換搭配 `xvfb-run` 執行虛擬有頭模式。
- **父行程管線責任**：父行程必須持續讀取 FD 4 並在結束時正確關閉管線與終止子行程，避免 Chrome 寫入阻塞或成為孤兒程序。

### 適用 Patch

無

## 基本使用方式

```bash
# 透過 FD 3/4 啟動無頭原版 Chrome（由 xdog 以 POSIX pipe + dup2 掛接）
google-chrome \
  --headless=new \
  --remote-debugging-pipe \
  --user-data-dir="$HOME/.local/share/xdog/profile" \
  --no-first-run \
  --no-default-browser-check \
  about:blank
```
