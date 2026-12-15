# xdog 總計畫

## 目的

建立一套純 Rust 實作、零第三方轉換代理站（如 FxTwitter）與零小眾逆向依賴的極簡跨平台 CLI 工具（`xdog`），直接透過 **Google 官方原版 Chrome** 與原廠 Chrome DevTools Protocol（**`--remote-debugging-pipe`**，不開啟任何 TCP 監聽埠），以 **CDP Network 攔截 X.com 原生回應為主、X Articles 混合 DOM 排版與狀態偵測為輔**，在 **macOS** 與 **Linux（無頭伺服器，ARM64／x86_64）** 上安全、乾淨地抓取 X.com 完整內容並供 AI Agent 直接消費。

## 分期策略與雙帳號隔離定位

1. **雙帳號隔離運作原則（透過 `--data-dir` 天然支援）**：
   - `xdog` 為單純由使用者或 AI Agent 偶爾觸發的命令列工具（抓完即結束，不做背景爬蟲與跨次排隊）。
   - 為將主力帳號風險壓到趨近零，建議採**雙帳號分工**：無頭 Linux 伺服器上僅透過獨立 `--data-dir` 登入**次要抓取帳號**（專責抓公開貼文／長文／Articles／Thread 內容）；主力帳號僅留在本機日常使用（未來 Phase 2 匯出書籤／Likes 網址清單）。嚴禁將同一份已登入 Profile 跨機共用。
2. **Phase 1（第一優先、本輪 SDD 鎖定範圍）**：給定一篇 X.com 網址，抓出完整內容（一般推文、長文 Note Tweet、X Articles、引用推文 Quote Tweet、作者完整 Thread 串文、展開連結與圖片／影片真實網址），固定輸出「**來源（URL）＋ 標題 ＋ 完整內容**」與機器可讀完整度帳本。
3. **Phase 2（後續擴充，不列入本輪實作）**：從使用者歷史記錄抓取「書籤（Bookmarks，含原生書籤資料夾）」與「喜歡的內容（Likes）」網址清單，直接串接 Phase 1 的 `xdog fetch` 管線。

## 使用情境（Phase 1）

| 角色 | 時機 | 要完成的結果 |
|---|---|---|
| 使用者 | 首次登入或憑證過期補登 | 執行 `xdog login [--data-dir <dir>]`；macOS 開啟原版 Chrome 視窗、無頭 Linux 伺服器啟動僅綁 `127.0.0.1` 的臨時虛擬畫面（`xvfb` + `x11vnc` + `novnc` 經 SSH 隧道），由使用者親手完成 X.com 登入與 2FA；登入態僅存於隔離 `--user-data-dir`（`chmod 700`）。 |
| 使用者 / AI Agent | 抓出指定 X.com 網址完整內容 | 執行 `xdog fetch <url> [--format md|json] [--out <path>] [--max-scrolls <n>] [--data-dir <dir>]`；立刻啟動抓取、抓完立刻結束，輸出「來源（URL）＋ 標題 ＋ 完整內容（圖影保留真實網址）」與完整度帳本。 |
| 使用者 / AI Agent | 檢查本機環境與安全狀態 | 執行 `xdog status`；純離線檢查 Chrome 執行檔與隔離 Profile 存在／權限（`0700`），不發起任何網路請求。 |
| 使用者 / AI Agent | 遇到登入牆、CAPTCHA 或 429 | CLI 立即 fail-fast 回傳明確語意錯誤碼（`AUTH_REQUIRED` / `CHALLENGE_DETECTED` / `RATE_LIMITED`），絕不自動重試或切 IP。 |

## 已確認需求（Phase 1）

### 核心功能與輸出契約
- **純 CLI 一次性工具**：收到網址立刻開抓、抓完立刻關 Chrome 結束；不開常駐 HTTP／MCP／TCP 埠，亦不做 15 秒跨次等待與排隊。
- **3 個 Phase 1 子指令**：`login`、`fetch`、`status`。
- **統一輸出契約**：必含「**來源（URL）＋ 標題 ＋ 完整內容（圖片與影片保留抓取當下觀察到的真實網址）**」與機器可讀完整度帳本（`completeness`: `full` / `partial` / `failed` 與逐項 `aspect_status`）。
  - **有抓到主文** → 正常輸出並回傳結束碼 `0`；物理上抓不到的缺塊（例如被刪／鎖推的引用推文）保留原網址＋一行簡短附註，並於完整度帳本明確標記，絕不讓下游誤把殘缺當全文。
  - **整篇抓不到** → 回傳明確非零錯誤碼與原因。
- **混合抓取策略**：
  - **一般推文、長文 Note Tweet、Quote Tweet（被引用者為截斷長文／Article 時自動補抓 1 層 `depth=1`）、雙向作者完整 Thread（自動展開折疊控制項＋三條件判定真正到底＋預設 `50` 次防呆安全上限）、圖片／影片真實 MP4 網址與展開連結** → **CDP Network GraphQL 攔截為主**。
  - **X Articles 長文章** → **DOM（`twitterArticleRichTextView` 讀取排版好的標題／段落／清單／程式碼／表格）＋ GraphQL（補齊封面圖、原圖／影片真實網址與內嵌推文 ID）混合模式**。

### 安全、防鎖號與紅隊防呆硬規則
1. **嚴格唯讀**：絕不執行任何 X.com 寫入動作（禁止發文、按讚、轉推、追蹤、增刪書籤）。
2. **雙帳號隔離 Profile ＋ 單實例鎖**：強制使用獨立 `--user-data-dir`（`0700`），絕不讀取主力 Chrome／Safari Profile；以 POSIX `flock` 防止同時開啟同一 Profile（衝突直接回傳 `LOCK_BUSY`）；絕不跨機共用同一份已登入 Profile。
3. **單一 Job 任務隔離與總預算**：每次導覽（主文 vs Quote `depth=1`）建立獨立 request ledger 防止 Network 事件混線；全 job 共享 URL 去重與捲動總預算（預設上限 `50` 次），達上限明確標記 `thread_limit_reached`。
4. **媒體對齊只認共同 ID（禁止順序盲配）**：DOM 與 GraphQL 媒體只以共同穩定 ID／可追溯連結對齊；對不起來的圖片／影片放入 `unmatched_media` 附件區並標記 `partial`，絕不猜測位置。
5. **遇風控／驗證牆／版面未知立即 Fail-Fast 或降級**：遇登入牆、CAPTCHA、429 或異常警告立即中止不重試、不切 IP；遇未知 Article 版面降級回報 `unsupported_layout`／`partial`，絕不靜默吐空文卻標成功。
6. **零憑證輸出與日誌最小化**：絕不將 `auth_token`、`ct0`、Cookie、Authorization header、完整原始 GraphQL 或頁面截圖寫入一般輸出或日誌。

### 開發與 SDD 規範
- 100% 沿用 [AGENTS.md](../../AGENTS.md) 與 [開發標準](../../standards/README.md)：僅 4 直接 Rust 依賴（`clap`、`libc`、`serde`、`serde_json`）、先規格再 BDD／TDD 逐案實作、逐檔 **90% Line Coverage Gate**（`config/coverage.toml`）、[specs/index.md](../../specs/index.md) SHA-256 同步索引，並配置 GitHub Actions 跨平台（macOS ARM64 ＋ Linux ARM64）CI 與自動打包。

## 交付分期與階段順序

| 階段 | 工作目的 | 放行條件 |
|---|---|---|
| **P0：SDD 骨架與 Phase 1 定案規格** | 完成全部基礎規範、依賴查證、雙帳號隔離定位與紅隊防呆條款 | 使用者拍板定案並推送至公開 GitHub repo |
| **P1：Phase 1 核心模組 BDD／TDD 實作與 CI／Release** | 初始化 `Cargo.toml`／`Cargo.lock`，逐案 TDD 實作 `tools`、`cdp`、`chrome`、`x`、`cli`、`main`、離線整合測試與 GitHub Actions（macOS／Linux ARM64） | `cargo test --locked` 離線測試全數通過 |
| **P2：Coverage Gate 與 SHA-256 索引核對** | 建立 `coverage-run`、`coverage-gate`、`config/coverage.toml` 並同步 `specs/index.md` SHA-256 | 逐檔 Line coverage ≥ 90% 且 gate 回傳 0 |
| **P3：macOS 本機真實 Chrome 顯式驗收** | 經使用者授權，執行 `#[ignore]` 顯式測試驗證真實 5 類 X 網址 | 實測完整度與 fail-fast 通過 |
| **P4：無頭 Linux ARM64 伺服器實機驗收** | 驗證官方 Linux ARM64 Chrome `.deb`、臨時 `xvfb+noVNC` 次帳登入與端到端抓取 | 無頭 Linux ARM64 端到端通過 |
| **Phase 2（後續規劃）** | 新增 `bookmarks`（含原生資料夾）與 `likes` 匯出網址清單，串接 `xdog fetch` | Phase 1 穩定後另行定案規格 |
