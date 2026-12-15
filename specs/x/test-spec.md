# x 測試規格

## 驗收原則

- 遵循 [SDD 規範](../../standards/sdd/standard.md) 與 [專案測試要求](../../standards/project/testing.md)。
- 全部預設測試離線執行，以 `FakeTransport` 與合成 GraphQL／DOM fixtures 覆蓋正常、邊界與防呆場景。

## BDD 測試案例

### X-T01：URL 白名單驗證與追蹤參數清理
對應規格：[spec.md](spec.md) `X-01`
- **Given**：合法 `x.com`／`twitter.com`／`mobile.x.com` 貼文與 `/i/article/<id>` 網址，以及非法外部／內網／`file://` 網址。
- **When**：呼叫 `normalize_url`。
- **Then**：合法網址標準化並去除追蹤參數；所有非法網址回傳 `XError::InvalidUrl`。

### X-T02：一般推文＋Note Tweet 長文＋展開連結＋真實圖影 URL（絕無 `blob:`）
對應規格：[spec.md](spec.md) `X-02`、`X-06`
- **Given**：合成 `TweetDetail` JSON，含 >280 字 Note Tweet、`t.co` 對應完整 `expanded_url`、多圖與 MP4 影片變體。
- **When**：呼叫 `fetch_url`。
- **Then**：輸出含 `source_url`、`title`、完整展開長文、真實展開連結與真實圖片／MP4 URL，`completeness == Full`。

### X-T03：Quote Tweet `depth=1` 補抓與獨立 Request Ledger 防混線＋Tombstone 保留原網址
對應規格：[spec.md](spec.md) `X-02`、`X-06`
- **Given**：（1）主文引用一篇被截斷的長文 Quote，假輸送層於主導覽與子導覽各自送出不同 `request_id` 的回應；（2）主文引用一篇已刪除／鎖推 Tombstone。
- **When**：分別呼叫 `fetch_url`。
- **Then**：（1）子導覽補抓被引用全文且未與主文回應混線，不超過 `depth=1`；（2）Tombstone 保留被引用原網址與 `Unavailable` 狀態，`completeness == Partial`。

### X-T04：X Articles 混合解析（DOM 排版＋GraphQL 共同 ID 對齊／`unmatched_media`／`UnsupportedLayout`）
對應規格：[spec.md](spec.md) `X-03`、`X-06`
- **Given**：（1）DOM 含標題、程式碼區塊、表格與具共同 `media_id` 之圖片，GraphQL 含對應原圖 URL 與 1 張無法對齊的額外媒體；（2）未知新版面 DOM 無法定位正文。
- **When**：分別呼叫 `fetch_url`。
- **Then**：（1）程式碼保留縮排換行、表格保留結構、可對齊媒體精準掛載、無法對齊媒體歸入 `unmatched_media` 並標 `Partial`；（2）未知版面降級為 `UnsupportedLayout`，不靜默標 `Full`。

### X-T05：雙向作者 Thread 串接（含前文＋後文）、排除路人回覆與 `max_scrolls` 上限標記
對應規格：[spec.md](spec.md) `X-04`、`X-SAFE-03`
- **Given**：丟入 Thread 第 2 篇網址（上有第 1 篇、下有第 3 篇與 2 篇路人回覆）；另備一組觸及 `max_scrolls = 2` 上限的長串文。
- **When**：分別呼叫 `fetch_url`。
- **Then**：第 1→2→3 篇作者貼文依序串接且完全排除路人；觸及上限者停止並標記 `Partial` 與 `"thread_limit_reached"`。

### X-T06：登入牆／CAPTCHA／HTTP 429 立即 Fail-Fast 不重試且零憑證外洩
對應規格：[spec.md](spec.md) `X-SAFE-01`、`X-SAFE-04`、`X-SAFE-05`
- **Given**：三組假輸送層分別模擬登入牆、CAPTCHA 挑戰頁與 HTTP 429，並於回應標頭夾帶假 `auth_token`。
- **When**：呼叫 `fetch_url`。
- **Then**：回傳 `AuthRequired`、`ChallengeDetected`、`RateLimited`；`Page.navigate` 嚴格僅呼 1 次（零重試），零寫入操作，輸出與錯誤不含任何憑證字串。

### X-T07：拒絕非法 `max_scrolls` 參數
對應規格：[spec.md](spec.md) `X-SAFE-03`
- **Given**：`FetchOptions { max_scrolls: 200, .. }`。
- **When**：呼叫 `fetch_url`。
- **Then**：未發送任何 CDP 指令即回傳 `XError::InvalidOption`。

## 案例追溯（P1 實作後同步實際測試名稱）

| 案例 ID | 預定測試位置（P1 建立） | 測試類型 | 執行類別 | 驗證重點 |
|---|---|---|---|---|
| X-T01 | `src/x/test.rs`／`x::test::normalize_url_whitelist_and_reject_ssrf` | 單元 | 預設 | 白名單標準化與拒絕 SSRF |
| X-T02 | `src/x/test.rs`／`x::test::fetch_note_tweet_links_and_media_full` | 單元 | 預設 | 來源／標題／長文／展開連結／真實圖影 URL |
| X-T03 | `src/x/test.rs`／`x::test::fetch_quote_depth1_ledger_isolation_and_tombstone` | 單元 | 預設 | `depth=1` 獨立帳本防混線與 Tombstone 保留原網址 |
| X-T04 | `src/x/test.rs`／`x::test::fetch_x_article_hybrid_id_alignment_and_degrade` | 單元 | 預設 | DOM＋GraphQL ID 對齊、`unmatched_media`、`UnsupportedLayout` |
| X-T05 | `src/x/test.rs`／`x::test::fetch_bidirectional_thread_and_scroll_limit` | 單元 | 預設 | 雙向作者串接、排除路人與上限標記 |
| X-T06 | `src/x/test.rs`／`x::test::fail_fast_on_auth_challenge_rate_limit_no_retry_and_no_credentials` | 單元 | 預設 | Fail-fast、零重試、零憑證外洩 |
| X-T07 | `src/x/test.rs`／`x::test::reject_out_of_range_max_scrolls` | 單元 | 預設 | 超界防呆拒絕 |

P2 邊界案例：`x::test::ledger_tracks_network_lifecycle_and_rejects_other_loader_events`、`x::test::author_quote_and_handle_helpers_resolve_safe_fallbacks`、`x::test::parsing_preserves_fallback_text_and_marks_unavailable_media_and_empty_content`、`x::test::thread_helpers_filter_authors_and_reconstruct_graph_edges`、`x::test::capture_thread_handles_disabled_zero_budget_natural_stop_and_author_boundary`、`x::test::parse_document_classifies_complete_and_truncated_quotes_and_article_urls`、`x::test::author_resolution_prefers_graphql_and_quote_uses_legacy_identifier`、`x::test::quote_fetch_stops_on_auth_challenge_and_rate_limit_states`、`x::test::recursive_thread_capture_avoids_wrong_conversations_and_cycles`、`x::test::fetch_url_consumes_finished_graphql_response_and_renders_dom_fallback`、`x::test::fetch_url_refuses_rate_limited_responses_before_reading_private_content`、`x::test::fetch_url_completes_quote_from_its_separate_request_ledger` 與 `x::test::fetch_url_marks_warning_pages_and_graphql_free_dom_thread_limits` 驗證解析、帳本、thread、錯誤與靜默判定邊界。
