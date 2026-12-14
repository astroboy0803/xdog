# x 測試規格

## 驗收原則

- 遵循 [SDD 規範](../../standards/sdd/standard.md) 與 [專案測試要求](../../standards/project/testing.md)。
- 預設測試全部離線，使用 `FakeTransport` 與合成 X GraphQL／DOM fixture 執行，絕不連網或啟動真實 Chrome。
- 真實 `x.com` 5 類網址驗證列為顯式測試（`#[ignore]`），須經使用者明示授權才執行。

## 測試範圍：URL 驗證、5 類內容解析、完整度判定與 5 條防鎖號規則

### X-T01：X.com 網址白名單驗證與追蹤參數清理
對應規格：[spec.md](spec.md) `X-01`
- **Given**：合法 `x.com`、`twitter.com`、`mobile.x.com` 貼文網址、`/i/article/<id>` 網址（含 `?s=20&t=xxx`），以及非白名單網址（`https://evil.com/status/1`、`http://127.0.0.1/status/1`、`file:///etc/passwd`）。
- **When**：呼叫 `normalize_url`。
- **Then**：合法網址標準化為 `https://x.com/...` 且移除追蹤參數；所有非白名單與無效 ID 網址皆回傳 `XError::InvalidUrl`。

### X-T02：一般推文＋Note Tweet 長文＋連結展開＋媒體資訊解析
對應規格：[spec.md](spec.md) `X-02`、`X-05`
- **Given**：假 `CdpTransport` 注入含 Note Tweet 長文（> 280 字）、`t.co` 短網址與多張圖片／影片變體的合成 `TweetDetail` GraphQL JSON。
- **When**：呼叫 `fetch_url`。
- **Then**：回傳 `XDocument`，`completeness == Full`，正文為完整展開長文、`t.co` 還原為 `expanded_url`、圖片與最高畫質影片 URL 齊全。

### X-T03：Quote Tweet 完整解析與被刪引用 Tombstone 處理
對應規格：[spec.md](spec.md) `X-02`、`X-05`
- **Given**：兩組合成 `TweetDetail` JSON：（1）含完整被引用推文；（2）被引用推文為 deleted／protected tombstone。
- **When**：分別呼叫 `fetch_url`。
- **Then**：（1）雙邊正文與作者完整且 `completeness == Full`；（2）主貼文完整、Quote 記錄 tombstone 原因，且 `completeness == Partial`、`missing_reasons` 非空。

### X-T04：X Articles Network 優先解析與 DOM 兜底標記
對應規格：[spec.md](spec.md) `X-03`、`X-05`
- **Given**：（1）含完整 Article 結構化區塊的 GraphQL JSON；（2）僅含預覽的 GraphQL JSON 搭配唯讀 DOM 回傳完整 Article 正文。
- **When**：分別呼叫 `fetch_url`。
- **Then**：（1）由 Network 擷取標題與段落並標記 `Full`；（2）啟用 DOM 兜底擷取正文並於 `aspect_status.article` 標示 `dom_fallback`。

### X-T05：作者完整 Thread 過濾路人回覆與 `max_scrolls` 截斷誠實標記
對應規格：[spec.md](spec.md) `X-04`、`X-05`、`X-SAFE-03`
- **Given**：合成對話樹包含作者 3 篇連續自回與 2 篇其他使用者回覆；另備一組超過 `max_scrolls = 1` 的長 Thread。
- **When**：呼叫 `fetch_url`。
- **Then**：作者 3 篇依序串接、路人回覆被完全排除；超限長 Thread 僅捲動 1 次即停止並回傳 `completeness == Partial` 與截斷原因。

### X-T06：防鎖號規則——登入牆／CAPTCHA／HTTP 429 立即 Fail-Fast 不重試
對應規格：[spec.md](spec.md) `X-SAFE-01`、`X-SAFE-04`、`X-SAFE-05`
- **Given**：三組假 `CdpTransport` 分別回傳：（1）登入牆 DOM 訊號；（2）CAPTCHA／Arkose 挑戰頁；（3）GraphQL HTTP `429` 回應；且假設回應標頭含敏感 `auth_token` 字串。
- **When**：分別呼叫 `fetch_url`。
- **Then**：立即回傳 `AuthRequired`、`ChallengeDetected`、`RateLimited`；對 `Page.navigate` 呼叫次數嚴格為 `1`（零自動重試），零寫入 CDP 指令，且錯誤訊息與輸出完全不含敏感憑證字串。

### X-T07：拒絕非法 `max_scrolls` 參數
對應規格：[spec.md](spec.md) `X-SAFE-03`
- **Given**：`FetchOptions { max_scrolls: 99, .. }`。
- **When**：呼叫 `fetch_url`。
- **Then**：未送出任何 CDP 指令即回傳 `XError::InvalidOption`。

## 測試實作

### 案例追溯（P1 實作後同步實際測試名稱）

| 案例 ID | 預定測試位置（P1 建立） | 測試類型 | 執行類別 | 前置資料與失敗控制 | 實際呼叫 | 結果與副作用檢查 | 測試後清理 |
|---|---|---|---|---|---|---|---|
| X-T01 | `src/x/test.rs`／`x::test::normalize_url_whitelist_and_reject_ssrf` | 單元 | 預設 | 合法與非法 URL 清單 | `normalize_url` | 標準化正確且拒絕非白名單 | 無 |
| X-T02 | `src/x/test.rs`／`x::test::fetch_note_tweet_links_and_media_full` | 單元 | 預設 | 合成 `TweetDetail` JSON | `fetch_url` | `Full`、全文展開、URL/媒體齊全 | 無 |
| X-T03 | `src/x/test.rs`／`x::test::fetch_quote_and_tombstone_partial` | 單元 | 預設 | 完整 Quote 與 Tombstone JSON | `fetch_url` | 完整／Partial 與 `missing_reasons` 正確 | 無 |
| X-T04 | `src/x/test.rs`／`x::test::fetch_x_article_network_and_dom_fallback` | 單元 | 預設 | Article JSON ＋ DOM 兜底 | `fetch_url` | 正文與來源標記正確 | 無 |
| X-T05 | `src/x/test.rs`／`x::test::fetch_thread_author_only_and_scroll_cap` | 單元 | 預設 | 混合回覆對話樹 ＋ 長 Thread | `fetch_url` | 排除路人回覆、達上限回 `Partial` | 無 |
| X-T06 | `src/x/test.rs`／`x::test::fail_fast_on_auth_challenge_rate_limit_no_retry` | 單元 | 預設 | 登入牆／CAPTCHA／429 模擬 | `fetch_url` | 對應錯誤碼、零重試、零憑證外洩 | 無 |
| X-T07 | `src/x/test.rs`／`x::test::reject_out_of_range_max_scrolls` | 單元 | 預設 | 超界 `max_scrolls` | `fetch_url` | 回 `InvalidOption` 且未發 CDP 指令 | 無 |
