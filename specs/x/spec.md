# x 規格（Phase 1：X.com 混合內容擷取與完整度帳本）

## 摘要

負責 X.com 網址白名單驗證、透過 [cdp](../cdp/spec.md) 以 **CDP Network 攔截原生 GraphQL 回應為主、X Articles 混合 DOM 排版與狀態偵測為輔**，擷取一般推文、長文（Note Tweet）、X Articles、引用推文（Quote Tweet，截斷時自動補抓 1 層 `depth=1`）與雙向作者完整 Thread 串文，嚴格執行防鎖號與防靜默污染規則，輸出固定含「**來源（URL）＋ 標題 ＋ 完整內容（圖片與影片保留真實網址）**」與機器可讀完整度帳本的 `XDocument`。

## 職責與邊界

本目標負責：

- 驗證並標準化 X.com 目標網址（防止任意網址 SSRF）。
- 為每次頁面導覽建立獨立 `RequestLedger`，隔離主文與 Quote `depth=1` 子導覽的 CDP Network 事件，避免回應串線。
- 追蹤 `Network.responseReceived` → `Network.loadingFinished` 後才呼叫 `Network.getResponseBody`，以「核心回應收齊 ＋ X API 相關請求短暫靜默 ＋ DOM 狀態核對」判定載入完成。
- 擷取一般推文、Note Tweet 全文、Quote Tweet（含 `depth=1` 補抓與 tombstone 保留原網址）、雙向作者完整 Thread、展開網址與抓取當下觀察到的圖片／影片真實 URL。
- 對 X Articles 採 DOM（`twitterArticleRichTextView` 讀取排版好的標題／段落／清單／程式碼／表格）＋ GraphQL（只以共同穩定 ID／可追溯關聯補齊封面、圖片／影片真實 URL 與內嵌推文 ID，禁止按順序盲配）混合模式。
- 強制落實防鎖號硬規則（`X-SAFE-01`～`X-SAFE-05`）與機器可讀完整度帳本（`X-06`）。

本目標不負責：

- 不負責啟動或終止 Chrome 子行程與管理 Profile 目錄（由 [chrome](../chrome/spec.md) 負責）。
- 不負責跨行程磁碟鎖與檔案寫入（由 [file_lock](../tools/file_lock/spec.md) 與 [atomic_file](../tools/atomic_file/spec.md) 負責）。

## 公開介面

| 名稱 | 類型 | 用途 | 對應規格 |
|---|---|---|---|
| `XTarget` | 結構 | 驗證後的標準化 X 目標（`kind`: Status / Article、`id`、`canonical_url`） | `X-01` |
| `FetchOptions` | 結構 | 抓取控制參數（`max_scrolls` 預設 `50`、防呆範圍 `0..=100`、`timeout_secs`） | `X-04`、`X-SAFE-03` |
| `Completeness` | 列舉 | `Full` / `Partial` / `Failed` | `X-06` |
| `AspectState` | 列舉 | `Complete` / `Partial` / `Unavailable` / `NotApplicable` / `UnsupportedLayout` | `X-06` |
| `XDocument` | 結構 | 統一輸出：必含 `source_url`、`canonical_url`、`title`、`captured_at`、主文／Thread／Article／Quote／媒體（含 `unmatched_media`）／展開連結、`completeness`、`aspect_status`、`missing_reasons` | `X-02`～`X-06` |
| `normalize_url` | 函式 | 驗證並標準化 X.com URL | `X-01` |
| `fetch_url` | 函式 | 執行唯讀混合擷取並回傳 `XDocument` | `X-02`～`X-06`、`X-SAFE-01`～`05` |

## 行為規格

### X-01：X.com 網址白名單驗證與標準化
- 僅接受 `https://`（或標準化為 `https://`）且主機名為 `x.com`、`www.x.com`、`mobile.x.com`、`twitter.com`、`www.twitter.com`、`mobile.twitter.com` 的網址。
- 支援 `/<handle>/status/<numeric_id>`、`/i/web/status/<numeric_id>`（`Status`）與 `/i/article/<numeric_id>`（`Article`）。
- 剝除追蹤參數（如 `s`、`t`），拒絕任何非白名單網域、內網 IP、`file://`、`javascript:` 或非純數字 ID，回傳 `XError::InvalidUrl`。

### X-02：獨立 Request Ledger、載入完成判定與 Network 優先擷取
- 每次頁面導覽建立獨立 `RequestLedger`（記錄該次導覽後的 `request_id` 與 URL）；嚴禁將前一次導覽的遲到回應歸入新任務。
- 必須等對應 `request_id` 收到 `Network.loadingFinished` 才呼叫 `Network.getResponseBody`；採「目標核心 GraphQL 回應收齊 ＋ 相關 X API 請求短暫靜默 ＋ DOM 無錯誤頁」確認載入完成。
- 解析規則：
  - **標題（`title`）**：X Article 取文章標題；一般推文／Thread 由作者與首句自動衍生精簡標題，確保每份輸出皆具備明確 `title`。
  - **一般推文與 Note Tweet 長文**：優先取 `note_tweet` 完整全文；若偵測 `is_expandable` 但缺長文本文，標記 `note_tweet: Partial` 與缺漏原因。
  - **連結與媒體**：將 `t.co` 還原為完整 `expanded_url`；提取抓取當下觀察到的圖片高畫質 URL、影片最高畫質 MP4 URL（絕不存 `blob:` 假網址）與 `alt_text`，並附擷取時間 `captured_at`。
  - **Quote Tweet 與 `depth=1` 補抓**：完整解析被引用推文；若被引用推文已刪／受保護不可見，保留其原網址（若有）與 `Unavailable` 狀態及一行附註。若被引用推文本身是被截斷的長文或 X Article，建立獨立子導覽與新 `RequestLedger` 補抓 1 層（與主任務共享 URL 去重集合與總預算，絕不重設 50 次上限，超過 `depth=1` 僅保留原網址不遞迴）。

### X-03：X Articles 混合擷取（DOM 排版 ＋ GraphQL 共同 ID 對齊）
- 優先由 DOM（`data-testid="twitterArticleRichTextView"` 等語意結構）抽取已排版好的標題、段落、清單、保留縮排換行的程式碼區塊（`<pre>/<code>`）與表格，同時保留內嵌推文 permalink 與位置。
- 以 GraphQL 回應補齊文章封面圖、圖片／影片真實 URL 與內嵌推文 ID。
- **嚴禁順序盲配**：媒體僅能透過共同穩定 ID（如 `media_id`／可追溯 URL 識別碼）或明確內嵌推文 ID 關聯至對應區塊；無法證明對齊的媒體一律放入 `unmatched_media` 附件區並將 `aspect_status.media` 標為 `Partial`，絕不以「DOM 第 N 張 = GraphQL 第 N 張」硬配。
- 若目標為 X Article 但頁面找不到預期結構且 GraphQL 無正文區塊，降級標記 `aspect_status.article = UnsupportedLayout` 與 `completeness = Partial`（或 `Failed`），絕不靜默吐空文卻標 `Full`。

### X-04：雙向作者完整 Thread 串文
- 從對話樹同時**向上追前文＋向下追後文**，僅串接與主貼文相同作者（`author_id`）且屬同一 `conversation_id` 的連續自回鏈，依回覆父子／時間順序排列；嚴禁混入他人回覆。
- 若存在折疊展開控制項，以非單語系特徵（ARIA／結構屬性而非寫死單一中文或英文文案）進行唯讀點擊展開，並等待新分頁請求完成。
- 滿足任一自然條件即停止：（1）分頁游標已耗盡；（2）作者自回鏈已結束（後續為他人留言）；（3）連續兩次捲動均無新增作者節點。
- 受全 job `max_scrolls` 防呆上限（預設 `50`）約束；若因達上限停止，明確標記 `completeness = Partial` 與 `missing_reasons` 包含 `"thread_limit_reached"`。

### X-05：防鎖號與安全硬規則（`X-SAFE-01`～`X-SAFE-05`）
- **`X-SAFE-01`（嚴格唯讀）**：僅限導向、唯讀網路攔截、唯讀 DOM 讀取與受限捲動／展開閱讀；禁止任何寫入操作（發文、按讚、轉推、追蹤、增刪書籤）。
- **`X-SAFE-02`（隔離 Profile 單實例邊界）**：僅操作 [chrome](../chrome/spec.md) 隔離 `0700` Profile，並配合單實例鎖。
- **`X-SAFE-03`（全 Job 總預算與自然延遲）**：`max_scrolls` 允許範圍 `0..=100`（預設 `50`，超界回傳 `XError::InvalidOption`），全 job（含 Quote 子導覽）共享總上限，每次捲動間套用隨機抖動延遲。
- **`X-SAFE-04`（風控／驗證牆立即 Fail-Fast）**：偵測到 HTTP `429`（`RateLimited`）、CAPTCHA／Arkose 挑戰（`ChallengeDetected`）、強制登入牆（`AuthRequired`）或帳號異常警告時立即中止，嚴禁自動重試、嚴禁切換出口／代理或指紋偽裝。
- **`X-SAFE-05`（零憑證與資料最小化）**：任何輸出與錯誤訊息絕不含 `auth_token`、`ct0`、Cookie、`Authorization` header、完整原始 GraphQL 或頁面截圖。

### X-06：機器可讀完整度帳本
- `XDocument` 必含 `completeness`（`Full` / `Partial` / `Failed`）、逐項 `aspect_status`（`text`、`note_tweet`、`article`、`quote`、`thread`、`media`、`links`）與 `missing_reasons: Vec<String>`。
- 凡物理上無法取得之項目（如已刪除或鎖推之 Quote），於對應結構保留原始 URL 與 `Unavailable` 狀態，並於 Markdown 輸出附一行簡短註記。

## 實作設計

- 程式位置：`src/x/mod.rs`（必要時拆分子檔，單元測試位於 `src/x/test.rs`）。
- 測試接點：注入 `CdpClient<FakeTransport>` 與可注入 `Sleeper`／`Clock`，離線測試須覆蓋一般推文、長文、X Articles（含程式碼／表格／未對齊媒體）、Quote（正常／`depth=1`／Tombstone）、雙向 Thread（含 50 次上限）、多語系與登入牆／CAPTCHA／429。
