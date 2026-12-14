# x 規格（Phase 1：X.com 內容擷取與完整度判定）

## 摘要

負責 X.com 網址白名單驗證、透過 [cdp](../cdp/spec.md) 以 **Network 攔截原生 GraphQL 回應為主、DOM 狀態偵測為輔** 擷取單篇推文、長文（Note Tweet）、X Articles、引用推文（Quote Tweet）與作者完整 Thread 串文，嚴格執行 5 條防鎖號硬規則，並輸出具明確完整度標記（`full` / `partial` / `failed`）的結構化 `XDocument`。

## 職責與邊界

本目標負責：

- 驗證並標準化 X.com 目標網址（防止任意網址 SSRF）。
- 驅動 CDP `Page.enable`、`Network.enable`、`Page.navigate`、攔截 X GraphQL 回應體並解析結構化內容（一般推文、Note Tweet、X Articles、Quote Tweet、作者自回 Thread、展開連結與媒體 metadata）。
- 透過唯讀 DOM 檢查偵測登入牆、CAPTCHA／Arkose 挑戰、HTTP 429、帳號鎖定警告，並於 X Article 缺少 GraphQL 正文區塊時提供唯讀可見文字兜底。
- 強制落實 5 條防鎖號硬規則（`X-SAFE-01`～`X-SAFE-05`）。
- 依明確規則計算 `completeness`（`full` / `partial` / `failed`）、逐項欄位狀態與 `missing_reasons`。

本目標不負責：

- 不負責啟動或終止 Chrome 子行程與管理 Profile 目錄（由 [chrome](../chrome/spec.md) 負責）。
- 不負責跨次呼叫的磁碟鎖與節流狀態落盤（由 [tools/file_lock](../tools/file_lock/spec.md) 與 [cli](../cli/spec.md) 協調）。
- 不負責 Phase 2 的書籤／Likes 歷史清單抓取（將於 Phase 2 另建規格並複用本模組資料結構）。

## 使用情境

| 使用者或呼叫端 | 使用時機 | 要完成的結果 |
|---|---|---|
| `cli` 模組 | 執行 `xdog fetch <url>` | 驗證 URL、攔截與解析 X.com 頁面內容，回傳含 `completeness` 的 `XDocument` 或穩定 `XError` |
| 離線單元／整合測試 | 驗證 5 類貼文解析與防鎖號規則 | 注入假 `CdpTransport` 與合成 GraphQL／DOM 回應，不連網完成驗證 |

## 依賴與前置條件

| 依賴或條件 | 用途 | 無法使用時的結果 |
|---|---|---|
| [cdp](../cdp/spec.md) | 執行 `Page`/`Network`/`Runtime` 指令與接收高頻網路事件 | 回傳 `XError::Cdp` |
| [serde / serde_json](../../dependencies/serde.md) | 解析 X GraphQL JSON 與序列化 `XDocument` | 無法解析的關鍵 payload 標記 `missing_reasons` 或回傳 `XError::Parse` |

## 引用方式

| 項目 | 內容 |
|---|---|
| 封裝形式 | 內部 Rust 模組 `crate::x` |
| 加入方式 | 於 `src/lib.rs` 匯出 |
| 引用方式 | 呼叫 `x::normalize_url(raw)` 與 `x::fetch_url(&mut cdp_client, &target, &options)`，範例見 [examples.md](examples.md) |

## 公開介面

### 公開項目摘要

| 名稱 | 類型 | 用途 | 對應規格 | 必要內部流程 |
|---|---|---|---|---|
| `XTarget` | 結構 | 驗證後的標準化 X 目標（`kind`: Status / Article、`id`、`canonical_url`） | `X-01` | 網域與路徑白名單驗證 |
| `FetchOptions` | 結構 | 抓取控制參數（`max_scrolls`、`scroll_jitter_ms`、`timeout_secs`） | `X-04`、`X-SAFE-03` | 上限檢查 |
| `Completeness` | 列舉 | `Full` / `Partial` / `Failed` | `X-05` | 逐項完整度判定 |
| `XDocument` | 結構 | 完整標準化輸出（主貼文、Thread 節點、Article、Quote、媒體、連結、`completeness`、`missing_reasons`） | `X-02`～`X-05` | Network 優先＋DOM 兜底彙整 |
| `normalize_url` | 函式 | 驗證並標準化 X.com URL | `X-01` | 無 |
| `fetch_url` | 函式 | 透過 `CdpClient` 執行唯讀擷取並回傳 `XDocument` | `X-02`～`X-05`、`X-SAFE-01`～`05` | Network 攔截＋DOM 風控檢查 |

## 行為規格

### 公開行為

#### X-01：X.com 網址白名單驗證與標準化
- 僅接受 `https://`（或明確轉正為 `https://`）且主機名為 `x.com`、`www.x.com`、`mobile.x.com`、`twitter.com`、`www.twitter.com`、`mobile.twitter.com` 的網址。
- 支援路徑模式：
  - `/<handle>/status/<numeric_id>`（以及 `/i/web/status/<numeric_id>`）→ `XTargetKind::Status`
  - `/i/article/<numeric_id>` → `XTargetKind::Article`
- 自動剝除追蹤用 query 參數（如 `s`、`t`），產生 `canonical_url`。
- 拒絕任何非白名單網域、內網 IP、`file://`、`javascript:` 或無法解析出純數字 ID 的 URL，回傳 `XError::InvalidUrl`。

#### X-02：Network 優先擷取（一般推文、Note Tweet、Quote、連結與媒體）
- 導向目標頁面前先啟用 CDP `Network.enable` 與 `Page.enable`。
- 監聽 `Network.responseReceived` 與 `Network.loadingFinished`，針對 X 內部 GraphQL 端點（例如路徑含 `/i/api/graphql/` 且對應 `TweetDetail`、`TweetResultByRestId` 或 Article 查詢）盡速呼叫 `Network.getResponseBody` 擷取 JSON。
- 解析規則：
  - **一般推文**：提取 `id`、`author_name`、`author_handle`、`created_at`、`text`（完整內容）。
  - **Note Tweet 長文**：優先取 `note_tweet.note_tweet_results.result.text` 完整長文，不得只留 280 字截斷版；若偵測到長文標記但完整本文缺失，標記 `note_tweet: Partial` 並寫入 `missing_reasons`。
  - **連結展開**：將內文中的 `t.co` 短網址依 `entities.urls` 還原為 `expanded_url`（同時保留原短網址映射）。
  - **媒體資訊**：提取圖片高畫質 URL、影片最高畫質 MP4 URL（若有）與替代文字 `alt_text`（僅存 metadata 與 URL，Phase 1 不自動下載大檔）。
  - **Quote Tweet**：完整解析被引用推文的作者、正文、連結與媒體；若被引用貼文已刪除、受保護或不可見，記錄 `tombstone` 與原因，不靜默忽略。

#### X-03：X Articles 擷取（Network 優先 ＋ DOM 兜底）
- 當貼文附帶 X Article 或目標為 `/i/article/<id>` 時：
  - 優先從攔截到的 GraphQL JSON 提取標題、封面圖與結構化正文區塊（段落、標題、清單、程式碼區塊、內嵌圖片）。
  - 若 GraphQL payload 僅有預覽或缺少正文區塊，則以唯讀 `Runtime.evaluate` 讀取頁面已渲染的 Article 正文節點作為兜底，並於 `aspect_status.article` 標註來源（`network` 或 `dom_fallback`）；若仍不完整則標記 `Partial` 與缺漏原因。

#### X-04：作者完整 Thread 串文擷取
- 從 `TweetDetail` 對話模組與後續捲動攔截到的回應中，僅串接**與主貼文相同作者（`author_id`）且屬於同一 `conversation_id` 的連續自回鏈**，依時間／回覆父子順序排列；嚴禁把其他使用者的回覆混入作者 Thread。
- 若存在延續串文且尚未達 `max_scrolls`（預設 `5`），於每次捲動前等待隨機抖動延遲（jitter），捲動後收集新增 GraphQL 回應；若沒有新增作者節點即提前結束。
- 若達 `max_scrolls` 仍有未展開之延續提示或「顯示更多回覆」無法取得，明確標記 `completeness: Partial` 與 `missing_reasons`（例如 `"thread truncated at max_scrolls limit"`）。

#### X-05：誠實完整度判定（`full` / `partial` / `failed`）
- `XDocument` 必含 `source_url`、`canonical_url`、`captured_at`、`completeness`、`aspect_status`（`text`、`note_tweet`、`article`、`quote`、`thread`、`media`）與 `missing_reasons: Vec<String>`。
- 判定規則：
  - **`Full`**：目標主體已完整取得，且所有適用項目（若有長文、Article、Quote、Thread、媒體）皆無缺漏。
  - **`Partial`**：已取得主要正文或部分節點，但至少一項適用內容缺漏（如長文截斷、Quote 被鎖、Thread 達捲動上限、Article 僅拿到預覽）。
  - **`Failed`**：無法取得有效主體內容（如貼文不存在／受保護不可見／解析全失敗）。

### 5 條防鎖號硬規則（規格不變量）

- **`X-SAFE-01`（嚴格唯讀）**：本模組發出之所有 CDP 指令與 JS 表達式僅限導向、唯讀網路攔截、唯讀 DOM 讀取與受限捲動；嚴禁觸發任何發文、按讚、轉推、追蹤、增刪書籤等寫入請求或點擊寫入按鈕。
- **`X-SAFE-02`（隔離 Profile 單實例邊界）**：必須在 [chrome](../chrome/spec.md) 提供的隔離 `0700` Profile 與 [file_lock](../tools/file_lock/spec.md) 單實例鎖內執行；本模組不接觸任何外部瀏覽器設定檔。
- **`X-SAFE-03`（捲動硬上限與自然延遲）**：`max_scrolls` 必為有限上限（預設 `5`，允許範圍 `0..=20`，超界回傳 `XError::InvalidOption`）；每次捲動之間強制套用隨機抖動延遲（非固定機械間隔）。
- **`X-SAFE-04`（風控／驗證牆立即 Fail-Fast）**：於 Network 回應或 DOM 狀態偵測到下列任一訊號時，**立即中止抓取並回傳對應錯誤，嚴禁自動重試、嚴禁嘗試解驗證碼、嚴禁切換代理或偽裝指紋**：
  - HTTP `429` 或頁面出現限流提示 → `XError::RateLimited`
  - CAPTCHA／Arkose／異常登入驗證挑戰頁 → `XError::ChallengeDetected`
  - 強制登入牆（未登入或 Session 失效） → `XError::AuthRequired`
- **`X-SAFE-05`（零憑證輸出）**：`XDocument`、`XError` 與任何診斷欄位皆不得包含 `auth_token`、`ct0`、`Cookie`、`Authorization` header 或本機 Profile 路徑。

## 錯誤與失敗行為

| 情境 | 穩定錯誤或結果 | 必要資料 | 副作用與禁止行為 |
|---|---|---|---|
| 非 X.com 網址或格式錯誤 | `XError::InvalidUrl(String)` | 失敗原因（不含敏感 query） | 不啟動導向 |
| 偵測到登入牆／Session 失效 | `XError::AuthRequired` | 固定診斷碼 `AUTH_REQUIRED` | 立即停止，不重試 |
| 偵測到 CAPTCHA／帳號驗證挑戰 | `XError::ChallengeDetected` | 固定診斷碼 `CHALLENGE_DETECTED` | 立即停止，不重試、不解碼 |
| 偵測到 HTTP 429／限流 | `XError::RateLimited` | 固定診斷碼 `RATE_LIMITED` | 立即停止，不重試 |
| 貼文刪除或受保護不可見 | `XDocument { completeness: Failed, ... }` | `missing_reasons` 說明不可見原因 | 不偽造正文 |
| 底層 CDP 失敗或逾時 | `XError::Cdp(CdpError)` | 原始錯誤類別 | 不輸出 Cookie／Header |

## 實作設計

### 實作位置與執行平台

| 項目 | 內容 |
|---|---|
| 程式位置 | `src/x/mod.rs`（單元測試位於 `src/x/test.rs`；必要時於 `src/x/` 拆分子檔如 `parser.rs`） |
| 執行平台與必要能力 | Rust 2021 edition；macOS ARM64 與 Linux ARM64／x86_64 |

### 測試接點

| 要控制的條件 | 接點或替代介面 | 正式環境限制 |
|---|---|---|
| CDP Network 與 DOM 回應 | 透過 `CdpClient<FakeTransport>` 注入合成 GraphQL JSON 與 DOM 狀態回應 | 正式環境僅接真實原版 Chrome FD 3/4 管線 |
| 捲動延遲與時間戳 | 可注入 `Sleeper`／`Clock` 閉包或 trait（測試用零延遲假時鐘） | 正式環境使用真實系統時鐘與隨機抖動延遲 |
