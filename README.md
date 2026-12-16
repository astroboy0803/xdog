# xdog

以純 Rust 實作的極簡跨平台 CLI 工具，透過 Google 官方原版 Chrome 與原廠 Chrome DevTools Protocol（`--remote-debugging-pipe`，不開 TCP 埠），以 **CDP Network 攔截 X.com 原生回應為主、X Articles 混合 DOM 排版與狀態偵測為輔**，讓使用者或終端機 AI Agent 安全、乾淨地抓取 X.com 完整內容。

## 核心原則

- **最小信任鏈**：僅依賴 Google 官方原版 Chrome 與 4 個主流 Rust 基礎套件（`clap`、`libc`、`serde`、`serde_json`，鎖定 `Cargo.lock`），不依賴第三方轉換代理站（如 FxTwitter）、小眾逆向庫、瀏覽器擴充或 Playwright／Puppeteer 框架。
- **零明文帳密交給 AI**：登入由使用者親手在隔離的專用 Chrome Profile（`chmod 700`）中完成；AI 僅透過純 CLI 取得結構化 Markdown／JSON，絕不接觸帳密或 Cookie。
- **不開常駐網路埠**：透過 `--remote-debugging-pipe` 經由父子行程管線溝通 CDP，無 `9222` 監聽埠、無公網暴露面；一次性執行，抓完立刻關閉 Chrome 結束。
- **誠實完整度帳本（絕不假成功）**：固定輸出「**來源（URL）＋ 標題 ＋ 完整內容（圖片與影片保留抓取當下觀察到的真實網址）**」與機器可讀完整度狀態；物理上無法取得的缺塊（如被刪除或鎖推之引用貼文）保留原網址＋一行簡短附註。
- **雙帳號隔離與防鎖號硬規則**：支援獨立 `--data-dir` 隔離 Profile（建議無頭 Linux 伺服器僅登入次要抓取帳號、主力帳號留在本機），搭配嚴格唯讀、單實例鎖、防呆捲動上限、遇驗證牆／429 立即 fail-fast、零憑證輸出。
- **跨平台（macOS ARM64 ＋ Linux 無頭伺服器 ARM64／x86_64）**：macOS 本機與無頭 Linux 伺服器共用同一份原始碼。

---

## 安裝方式

### 前置需求
- **macOS**：已安裝 Google 官方原版 Chrome（`/Applications/Google Chrome.app/Contents/MacOS/Google Chrome`）。
- **Linux（無頭伺服器，ARM64／x86_64）**：已安裝 Google 官方原版 Chrome（如 Linux ARM64 `.deb`）；若需於無頭環境執行 `xdog login --xvfb`，另需安裝 `xvfb`、`x11vnc`、`novnc`（`websockify`）。

### 方法一：從 GitHub Releases 下載預編譯單檔（推薦）

前往 [GitHub Releases](https://github.com/astroboy0803/xdog/releases) 下載對應平台單一執行檔與 `.sha256` 校驗檔，驗證後安裝至 `PATH`：

```bash
# macOS (Apple Silicon / ARM64)
curl -fL -o xdog-darwin-arm64 "https://github.com/astroboy0803/xdog/releases/latest/download/xdog-darwin-arm64"
curl -fL -o xdog-darwin-arm64.sha256 "https://github.com/astroboy0803/xdog/releases/latest/download/xdog-darwin-arm64.sha256"
shasum -a 256 -c xdog-darwin-arm64.sha256
install -m 755 xdog-darwin-arm64 ~/.local/bin/xdog

# Linux (ARM64)
curl -fL -o xdog-linux-arm64 "https://github.com/astroboy0803/xdog/releases/latest/download/xdog-linux-arm64"
curl -fL -o xdog-linux-arm64.sha256 "https://github.com/astroboy0803/xdog/releases/latest/download/xdog-linux-arm64.sha256"
sha256sum -c xdog-linux-arm64.sha256
install -m 755 xdog-linux-arm64 ~/.local/bin/xdog
```

### 方法二：從原始碼建置（Rust）

```bash
git clone git@github.com:astroboy0803/xdog.git
cd xdog
cargo build --locked --release
install -m 755 target/release/xdog ~/.local/bin/xdog
```

---

## 登入與雙帳號隔離設定

`xdog` 預設將隔離 Chrome Profile 存放於 `~/.local/share/xdog/profile`（權限 `0700`），絕不讀取日常主力 Chrome／Safari Profile，亦支援以 `--data-dir` 或環境變數 `XDOG_DATA_DIR` 指定獨立資料目錄。

### 建議：雙帳號分工（大幅降低主力帳號風險）
- **無頭 Linux 伺服器**：僅登入**次要抓取帳號**（例如 `--data-dir ~/.local/share/xdog-fetcher`），專門負責抓取公開推文、長文、X Articles 與 Thread。
- **本機 macOS**：主力帳號僅留在本機日常使用（與未來 Phase 2 匯出書籤／Likes 網址清單）。
- **嚴禁跨機共用**：切勿將同一份已登入 Profile 複製到兩台機器或兩個不同 IP 同時使用。

### 1. macOS 登入（原生視窗）

```bash
xdog login
# 或指定獨立目錄：
xdog login --data-dir ~/.local/share/xdog-fetcher
```

執行後會開啟隔離 Profile 的原版 Chrome 視窗並導向 X.com 登入頁；親手完成登入與 2FA 後直接關閉視窗即可。

### 2. 無頭 Linux 伺服器登入（臨時 `127.0.0.1` noVNC ＋ SSH 隧道）

在無頭 Linux 伺服器執行：

```bash
xdog login --xvfb --data-dir ~/.local/share/xdog-fetcher
```

於本機電腦另開終端機建立 SSH 隧道（僅轉發本機 loopback，不暴露公網）：

```bash
ssh -L 6080:127.0.0.1:6080 <user>@<linux-server>
```

用本機瀏覽器開啟 `http://127.0.0.1:6080` 完成人工登入與 2FA；登完回到伺服器終端機按 `Ctrl+C`，`xdog` 會自動清理所有 `xvfb`/`x11vnc`/`novnc`/Chrome 子行程，僅保留 `0700` 隔離 Profile。

---

## 操作手冊與常用範例

### 1. 抓取完整內容（`xdog fetch`）

> **平台推薦模式（零指紋／零 UA 偽裝）**：
> - **macOS 桌面環境**：建議加上 `--headed`，啟動未改裝原版 Chrome 視窗並透過 `--remote-debugging-pipe` 抓取，避免無頭特徵觸發網站防護。
> - **無頭 Linux 伺服器**：建議加上 `--xvfb`，於虛擬顯示器內啟動未改裝原版 Chrome 抓取。

```bash
# macOS 推薦：以原版有頭 Chrome 抓取（不改 UA 或瀏覽器指紋），輸出精簡 Markdown
xdog fetch "https://x.com/example/status/1234567890" --headed

# 無頭 Linux 推薦：以虛擬有頭模式抓取並指定隔離帳號資料目錄
xdog fetch "https://x.com/example/status/1234567890" --xvfb --data-dir ~/.local/share/xdog-fetcher

# 輸出結構化 JSON（含機器可讀完整度帳本）
xdog fetch "https://x.com/example/status/1234567890" --headed --format json

# 原子寫入檔案（0600 權限），stdout 僅回傳簡短摘要
xdog fetch "https://x.com/example/status/1234567890" --headed --out /tmp/article.md

# 調整長 Thread 防呆捲動上限（預設自動滑到真正結尾，防呆上限 50 次，允許 0..=100）
xdog fetch "https://x.com/example/status/1234567890" --headed --max-scrolls 80
```

若同時指定 `--xvfb` 與 `--headed`，會優先使用 `--xvfb`。Linux 無桌面環境請使用 `--xvfb`。

### 2. 離線檢查環境與 Profile 權限（`xdog status`）

```bash
# 純離線檢查 Chrome 路徑與 Profile 0700 權限，不發起任何網路請求
xdog status
xdog status --format json --data-dir ~/.local/share/xdog-fetcher
```

---

## 輸出格式與語意結束碼

### Markdown 輸出結構
每筆成功輸出皆包含固定區段：
1. **標題（`# ...`）**：X Article 取文章標題；一般推文／Thread 由作者與首句衍生精簡標題。
2. **中繼資訊**：來源 URL（`canonical_url`）、擷取時間（`captured_at`）、完整度狀態（`full` / `partial`）。
3. **完整正文**：展開後的長文（Note Tweet）、X Article（保留標題／清單／程式碼區塊／表格）、雙向作者完整 Thread。
4. **圖片與影片真實網址**：高畫質原圖 URL 與影片真實 MP4 URL（絕不輸出無效 `blob:` 網址）；無法對齊文章區塊的媒體會單獨列於未對齊附件區。
5. **引用推文與缺塊附註**：Quote Tweet 截斷長文／Article 自動補抓 1 層（`depth=1`）；若原引用貼文已刪除或設為不公開，直接保留原網址並附一行簡短註記。

### 穩定語意結束碼

| 結束碼 | 意義 | 建議處置 |
| :---: | :--- | :--- |
| `0` | 成功（`full` 或已取得主文之 `partial`） | 正常讀取內容；若為 `partial` 請檢視缺項與附註 |
| `2` | CLI 參數錯誤、非 X.com 網址（`InvalidUrl`）或超界選項 | 修正呼叫參數或網址 |
| `11` | `FAILED`（整篇無法取得主文，如貼文已刪或鎖推） | 保留原網址並標記不可存取 |
| `12` | `AUTH_REQUIRED`（未登入或 Session 失效） | 由使用者親手重跑 `xdog login` |
| `13` | `CHALLENGE_DETECTED`（偵測到 CAPTCHA／安全驗證） | **立即停手不重試**，交由人工確認 |
| `14` | `RATE_LIMITED`（HTTP 429 或限流） | **立即停手不重試**，靜待冷卻 |
| `15` | `LOCK_BUSY`（另一 `xdog` 實例正在使用同一 Profile） | 稍後再試，不併發操作同一 Profile |
| `1` | 其他執行期／Chrome／CDP／I/O 錯誤 | 檢視 stderr 診斷訊息 |

---

## 給 AI Agent 呼叫的最佳實務

- **省 Token 預設**：直接呼叫 `xdog fetch "<url>"` 取得精簡 Markdown，或加 `--out <path>` 落盤後再讀取；需要程式化判斷完整度帳本時加 `--format json`。
- **尊重 Fail-Fast**：若結束碼為 `12`、`13` 或 `14`，AI Agent 必須立即回報使用者處理，**絕不可自動迴圈重試**。
- **零憑證原則**：切勿要求使用者在對話中貼出帳號密碼或 Cookie；所有登入一律交由使用者自行執行 `xdog login`。

---

## 分期範圍

- **Phase 1（已完成核心、覆蓋率門檻與 macOS 真實瀏覽器驗收）**：給定 X.com 網址，抓出一般推文、長文（Note Tweet）、X Articles、引用推文（Quote Tweet，含內層長文／Article `depth=1` 補抓）與雙向作者完整 Thread 串文。
- **Phase 2（後續擴充）**：從使用者歷史記錄抓取書籤（Bookmarks，含原生書籤資料夾）與喜歡的內容（Likes）網址清單，直接串接 Phase 1 管線。

## 專案文件入口

| 用途 | 路徑 |
|---|---|
| 總計畫與需求範圍 | [plans/xdog/plan.md](plans/xdog/plan.md) |
| 系統架構、安全邊界與防鎖號規則 | [plans/xdog/architecture.md](plans/xdog/architecture.md) |
| 未完成待辦與驗收步驟 | [plans/xdog/tasks.md](plans/xdog/tasks.md) |
| 開發與 SDD 規範 | [standards/README.md](standards/README.md) |
| 程式與 SDD 索引 | [specs/index.md](specs/index.md) |
| 第三方依賴查證 | [dependencies/README.md](dependencies/README.md) |
