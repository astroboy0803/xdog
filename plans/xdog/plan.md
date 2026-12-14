# xdog 總計畫

## 目的

建立一套純 Rust 實作、零第三方轉換代理站（如 FxTwitter）與零小眾逆向依賴的極簡跨平台 CLI 工具（`xdog`），直接透過 **Google 官方原版 Chrome** 與原廠 Chrome DevTools Protocol（**`--remote-debugging-pipe`**，不開啟任何 TCP 監聽埠），以 **CDP Network 攔截 X.com 原生回應為主、DOM 狀態偵測為輔**，在 **macOS 本機** 與 **無頭 Linux VPS（Oracle Cloud Ubuntu ARM64）** 上安全、乾淨地抓取 X.com 完整內容並供 AI Agent 直接消費。

## 分期策略

1. **Phase 1（第一優先、本輪 SDD 鎖定範圍）**：給定一篇 X.com 網址，抓出完整內容（一般推文、長文 Note Tweet、X Articles、引用推文 Quote Tweet、作者完整 Thread 串文、展開連結與媒體資訊），並明確輸出 `completeness`（`full` / `partial` / `failed`）與缺漏原因。
2. **Phase 2（後續擴充，不列入本輪實作）**：從使用者 X.com 歷史記錄抓取「書籤（Bookmarks，含原生書籤資料夾）」與「喜歡的內容（Likes）」的網址清單，直接串接 Phase 1 的 `xdog fetch` 管線。

## 使用情境（Phase 1）

| 角色 | 時機 | 要完成的結果 |
|---|---|---|
| 使用者 | 首次登入或憑證過期補登 | 執行 `xdog login`；macOS 開啟原版 Chrome 視窗、OCI Linux 啟動僅綁 `127.0.0.1` 的臨時虛擬畫面（`xvfb` + `x11vnc` + `novnc` 經 SSH 隧道），由使用者親手完成 X.com 登入與 2FA；登入態僅存於隔離 `--user-data-dir`（`chmod 700`）。 |
| 使用者 / AI Agent | 抓出指定 X.com 網址完整內容 | 執行 `xdog fetch <url> [--format md|json] [--out <path>] [--max-scrolls <n>] [--min-interval-secs <n>] [--fail-on-partial]`；取得乾淨 Markdown 或結構化 JSON，內含明確 `completeness`（`full` / `partial` / `failed`）與逐項缺漏理由。 |
| 使用者 / AI Agent | 檢查本機環境與安全狀態 | 執行 `xdog status`；純離線檢查 Chrome 執行檔、隔離 Profile 存在與權限（`0700`）、節流冷卻狀態，不發起任何網路請求。 |
| 使用者 / AI Agent | 遇到登入牆、CAPTCHA 或 429 | CLI 立即 fail-fast 回傳明確語意錯誤碼（`AUTH_REQUIRED` / `CHALLENGE_DETECTED` / `RATE_LIMITED`），絕不自動重試或切 IP，保護 X 帳號。 |

## 已確認需求（Phase 1）

### 核心功能與介面
- **純 CLI 單一執行檔**：不開常駐 HTTP／MCP 伺服器或任何 TCP 監聽埠，同機由 AI Agent 直接呼叫 shell 執行。
- **3 個 Phase 1 子指令**：`login`、`fetch`、`status`。
- **抓取覆蓋範圍（`xdog fetch <url>`）**：
  - 支援標準化與驗證 `x.com/<user>/status/<id>`、`twitter.com/<user>/status/<id>`、`mobile.x.com/...`、`x.com/i/article/<id>`；拒絕非 X.com 網域（防止 SSRF）。
  - **一般推文**：完整正文、作者名稱與 `@handle`、發布時間、將 `t.co` 還原為真實展開網址、圖片與影片媒體 URL／metadata。
  - **長文（Note Tweet）**：完整展開超過 280 字的長文，不允許截斷卻標示 `full`。
  - **X Articles**：擷取標題、封面圖、正文結構化段落／Markdown（Network 原生回應優先，必要時以 DOM 讀出可見文字兜底並於 `completeness` 誠實標記來源與缺漏）。
  - **引用推文（Quote Tweet）**：同時保留外層推文與被引用推文的完整資訊（含作者、正文、連結、媒體）；若被引用推文已刪除或受保護不可見，保留 tombstone 狀態與原因。
  - **完整 Thread 串文**：嚴格過濾並按順序串接同一作者於該 `conversation_id` 的自回鏈（絕不混入路人回覆）；超長 Thread 於 `--max-scrolls` 硬上限內自然捲動載入，若達上限或仍有未展開節點，明確標記 `completeness: partial`。
- **誠實完整度輸出（絕不假成功）**：
  - 統一輸出結構含：`completeness`（`full` / `partial` / `failed`）、`items`（逐項欄位狀態：`text`、`note_tweet`、`article`、`quote`、`thread`、`media`）、`missing_reasons[]`、`source_url`、`captured_at`。
  - 預設 stdout 輸出精簡 AI 友善 Markdown（頂部附完整度摘要），`--format json` 輸出結構化 JSON；支援 `--out <path>` 原子寫入落盤（`0600`）。

### 5 條防鎖號硬規則（正式規格不變量）
1. **規則 1（嚴格唯讀）**：全系統絕不執行任何 X.com 寫入動作（禁止發文、按讚、轉推、追蹤、增刪書籤）。
2. **規則 2（隔離專用 Profile ＋ 單實例鎖，絕不雙機共用）**：強制使用獨立 `--user-data-dir`（`chmod 700`），絕不讀取日常主力 Chrome／Safari Profile；以 POSIX `flock` 鎖定 Profile，同一時刻僅允許 1 個 Chrome 實例使用該 Profile，並於文件與 `status` 提醒使用者切勿在兩台機器／兩地 IP 同時共用同一份已登入 Profile。
3. **規則 3（低頻節流 ＋ 捲動硬上限）**：跨次呼叫透過本機狀態檔強制最小請求間隔（`--min-interval-secs`，預設 `15` 秒）；單次抓取的捲動次數受 `--max-scrolls` 硬上限約束（預設 `5` 次），每次捲動間加入自然隨機延遲（jitter）。
4. **規則 4（遇風控／驗證牆立即 Fail-Fast）**：DOM 或 Network 偵測到登入牆、CAPTCHA／Arkose 挑戰、HTTP `429`、帳號異常警告或回應突變時，**立即中止並回傳明確非零錯誤碼**；嚴禁自動重試、嚴禁自動解驗證碼、嚴禁代理／IP 輪換與指紋偽裝。
5. **規則 5（零憑證輸出）**：任何情況下不得將 `auth_token`、`ct0`、Cookie、Authorization header 或本機 Profile 敏感路徑輸出至 stdout、stderr、JSON 結果或錯誤日誌。

### 開發與 SDD 規範
- 100% 沿用 [AGENTS.md](../../AGENTS.md) 與 [開發標準](../../standards/README.md)：
  - 最小信任鏈：僅 4 個直接 Rust 依賴（`clap`、`libc`、`serde`、`serde_json`），全部鎖死 `Cargo.lock`。
  - 先規格（P0）再 BDD／TDD 逐案實作（P1）；離線預設測試（`cargo test --locked`，假 CDP 管線＋合成 X GraphQL/DOM 回應）與真實 Chrome 顯式測試（`#[ignore]`）嚴格分離。
  - 逐檔 **90% Line Coverage Gate**（`config/coverage.toml`）與 [specs/index.md](../../specs/index.md) SHA-256 同步索引。
  - 先以獨立 SDD repo 驗證 Phase 1 穩定，後續再評估與主題一 `gchat` 抽取共用 `cdp`／`chrome` crate。

## 非目標

- 不導入任何第三方轉換代理站（FxTwitter／VxTwitter／Jina Reader）或小眾 X 逆向套件（`twikit`／`twitter-cli`／`bird`）。
- 不導入 Node.js、Python、Playwright、Patchright、Puppeteer 或 Computer Use 截圖點擊。
- 不購買或整合付費 X API。
- 本輪（Phase 1）不實作書籤／Likes 列表抓取（留待 Phase 2 擴充）、不做知識／娛樂自動分類過濾。
- 不做常駐 HTTP／MCP Server 或多帳號池輪詢。

## 交付分期與階段順序

| 階段 | 工作目的 | 放行條件 |
|---|---|---|
| **P0：SDD 骨架與 Phase 1 核心規格** | 完成 `README.md`、`AGENTS.md`、`standards/`、`plans/xdog/`、`dependencies/` 與 Phase 1 核心 `specs/`（`cdp`、`chrome`、`x`、`cli`、`tools`），將 5 條防鎖號硬規則寫入規格 | 使用者審閱並拍板 P0 規格；本階段不建 `Cargo.toml`、不寫正式碼、不建 GitHub repo |
| **P1：Phase 1 核心模組 BDD／TDD 實作** | 由專責開發 Codex（`q2-dev`）依 TDD（Red → Green → Refactor）逐案實作 `cdp`、`chrome`、`x`、`cli`、`tools` 與 `main` | `cargo test --locked` 離線測試全數通過（涵蓋 5 類內容與 5 條防鎖號規則） |
| **P2：Coverage Gate 與 SHA-256 索引核對** | 建立 `coverage-run`、`coverage-gate` 與 `config/coverage.toml`，同步 [specs/index.md](../../specs/index.md) SHA-256 | 自研正式檔逐檔 Line coverage ≥ 90% 且 gate 回傳 0 |
| **P3：macOS 本機住宅 IP 真實 Chrome 顯式驗收** | 經使用者授權，以 `#[ignore]` 顯式測試驗證真實 5 類 X 網址（一般推文、Note Tweet、X Articles、Quote、Thread） | 實測完整度與防鎖號 fail-fast 行為驗證通過並記錄限制 |
| **P4：OCI Linux ARM64 實機驗收與發布** | 驗證官方 Linux ARM64 Chrome `.deb`、臨時 `xvfb+noVNC` 登入與受控低頻抓取策略；視確認建立 GitHub repo 與 Releases | OCI ARM64 端到端驗證通過 |
| **Phase 2（後續規劃）** | 新增 `xdog bookmarks`（含原生資料夾）與 `xdog likes` 匯出網址清單，串接 `xdog fetch` | Phase 1 穩定後另行定案 Phase 2 規格 |

## 正式文件入口

| 文件 | 用途 |
|---|---|
| [README.md](../../README.md) | 專案介紹與核心原則 |
| [AGENTS.md](../../AGENTS.md)、[開發標準](../../standards/README.md) | AI 工作規則、SDD／BDD／TDD 與測試規範 |
| [architecture.md](architecture.md) | 系統架構、資料流、完整度狀態機與防鎖號邊界 |
| [tasks.md](tasks.md) | 未完成待辦與各階段執行步驟 |
| [specs/index.md](../../specs/index.md) | 正式程式與主要 SDD 的 SHA-256 對照索引 |
| [dependencies/README.md](../../dependencies/README.md) | 第三方 crate 與外部程式查證入口 |
