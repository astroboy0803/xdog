# xdog

以純 Rust 實作的極簡跨平台 CLI 工具，透過 Google 官方原版 Chrome 與原廠 Chrome DevTools Protocol（`--remote-debugging-pipe`，不開 TCP 埠），以 **CDP Network 攔截 X.com 原生回應為主、DOM 狀態偵測為輔**，讓終端機 AI Agent 或使用者安全、乾淨地抓取 X.com 完整內容。

## 核心原則

- **最小信任鏈**：僅依賴 Google 官方原版 Chrome 與極少數主流 Rust 基礎套件（`clap`、`libc`、`serde`、`serde_json`，鎖定 `Cargo.lock`），不依賴第三方轉換代理站（如 FxTwitter）、小眾逆向庫、瀏覽器擴充或 Playwright／Puppeteer 框架。
- **零明文帳密交給 AI**：登入由使用者親手在隔離的專用 Chrome Profile（`chmod 700`）中完成；AI 僅透過純 CLI 取得結構化 Markdown／JSON，絕不接觸帳密或 Cookie。
- **不開常駐網路埠**：透過 `--remote-debugging-pipe` 經由父子行程管線溝通 CDP，無 `9222` 監聽埠、無公網暴露面。
- **誠實完整度帳本（絕不假成功）**：每次抓取皆輸出統一結構「**來源（URL）＋ 標題 ＋ 完整內容（圖片與影片保留真實網址）**」與機器可讀完整度狀態（`complete` / `partial` / `unavailable`），物理缺塊保留原網址＋一行簡短附註。
- **雙帳號隔離與防鎖號硬規則**：支援獨立 `--data-dir` 隔離 Profile（建議無頭 Linux 伺服器僅登入次要抓取帳號、主力帳號留在本機），搭配嚴格唯讀、單實例鎖、防呆捲動上限、遇驗證牆／429 立即 fail-fast、零憑證輸出。
- **跨平台（macOS ARM64 ＋ Linux 無頭伺服器 ARM64／x86_64）**：macOS 本機與無頭 Linux 伺服器共用同一份原始碼。

## 分期範圍

- **Phase 1（目前規格與首發目標）**：給定 X.com 網址，抓出一般推文、長文（Note Tweet）、X Articles、引用推文（Quote Tweet）與作者完整 Thread 串文（含展開連結與媒體資訊）。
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
