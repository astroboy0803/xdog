# cli 測試規格

## 驗收原則

- 遵循 [SDD 規範](../../standards/sdd/standard.md) 與 [專案測試要求](../../standards/project/testing.md)。
- 全部預設案例使用暫存目錄與假 `FetchBackend` 離線執行。

## BDD 測試案例

### CLI-T01：無效網址立即以結束碼 2 失敗且不碰鎖或後端
對應規格：[spec.md](spec.md) `CLI-02`、`CLI-03`
- **Given**：暫存 `data_dir` 與記錄呼叫次數的假後端。
- **When**：執行 `xdog fetch https://example.com/status/1`。
- **Then**：結束碼為 `2`，後端呼叫次數為 `0`。

### CLI-T02：正常抓取輸出「來源＋標題＋完整內容」Markdown／JSON 與 `--out` 原子落盤
對應規格：[spec.md](spec.md) `CLI-02`
- **Given**：假後端回傳 `Full` 的 `XDocument`（含來源、標題、正文與圖影真實網址）。
- **When**：分別以 `--format md`、`--format json` 與 `--out <tmp>/post.md` 執行 `fetch`。
- **Then**：結束碼 `0`；Markdown 含來源、標題、正文與圖影網址；JSON 含完整度帳本；`post.md` 權限為 `0600`。
- 若輸出含完整 Quote，Markdown 另附 Quote 來源 URL 與引用正文。

### CLI-T03：`Partial` 正常結束並附註、`Failed` 與風控錯誤碼精確映射
對應規格：[spec.md](spec.md) `CLI-03`
- **Given**：假後端分別回傳 `Partial`（含缺塊原網址）、`Failed`、`AuthRequired`、`ChallengeDetected`、`RateLimited`。
- **When**：執行 `fetch`。
- **Then**：`Partial` 回 `0` 且輸出內含缺塊原網址附註；其餘精確回傳 `11`／`12`／`13`／`14` 且 stderr 含對應固定診斷碼。

### CLI-T04：獨佔鎖衝突立即回傳 `LOCK_BUSY`（不排隊、不等待）
對應規格：[spec.md](spec.md) `CLI-02`、`CLI-03`
- **Given**：暫存 `data_dir` 的 `lock` 已被預先持有。
- **When**：執行 `xdog fetch https://x.com/example/status/1234567890`。
- **Then**：立即回傳結束碼 `15`（`LOCK_BUSY`），不呼叫後端。

### CLI-T05：`xdog status` 純離線回報環境與權限警告
對應規格：[spec.md](spec.md) `CLI-04`
- **Given**：暫存 `data_dir` 內含權限不安全（`0755`）的 `profile/` 目錄。
- **When**：執行 `xdog status --format json`。
- **Then**：結束碼 `0`，JSON 明確回報權限警告，且完全未呼叫任何網路或瀏覽器後端。

### CLI-T06：離線端到端串接 CLI、CDP、X 解析與原子輸出
對應規格：[spec.md](spec.md) `CLI-02`、`CLI-03`
- **Given**：假 CDP 傳輸回傳合成推文資料與暫存資料目錄。
- **When**：透過 `xdog fetch --out` 執行完整流程。
- **Then**：結束碼 `0`，Markdown 包含來源與正文，輸出檔由 `0600` 原子寫入。

### CLI-T07：binary 入口保留無效網址的語意結束碼
對應規格：[spec.md](spec.md) `CLI-02`、`CLI-03`
- **Given**：假後端與非法外部網址。
- **When**：透過 binary 入口呼叫 `run_main_with`。
- **Then**：回傳結束碼 `2`，不呼叫後端。

`src/lib.rs` 僅宣告並匯出各正式模組，沒有獨立執行行為；其行為由各模組測試驗證。

## 案例追溯（P1 實作後同步實際測試名稱）

| 案例 ID | 預定測試位置（P1 建立） | 測試類型 | 執行類別 | 驗證重點 |
|---|---|---|---|---|
| CLI-T01 | `src/cli/test.rs`／`cli::test::fetch_rejects_invalid_url_without_backend` | 單元 | 預設 | 結束碼 2、後端未呼叫 |
| CLI-T02 | `src/cli/test.rs`／`cli::test::fetch_outputs_md_json_and_atomic_file` | 單元 | 預設 | 來源／標題／內容／圖影網址與 `0600` 檔案 |
| CLI-T03 | `src/cli/test.rs`／`cli::test::exit_codes_for_partial_failed_and_safety_errors` | 單元 | 預設 | 結束碼 0/11/12/13/14 精確 |
| CLI-T04 | `src/cli/test.rs`／`cli::test::lock_busy_returns_immediately_without_queue` | 單元 | 預設 | 結束碼 15 立即返回 |
| CLI-T05 | `src/cli/test.rs`／`cli::test::status_offline_reports_profile_permission_warning` | 單元 | 預設 | 離線回報警告且零網路呼叫 |
| CLI-T06 | `tests/e2e_offline.rs`／`offline_fetch_runs_cli_cdp_x_and_atomic_output` | 整合 | 預設 | 假 CDP 傳輸穿過 X 解析、CLI 與 `0600` 原子輸出 |
| CLI-T07 | `src/main/test.rs`／`test::main_maps_invalid_url_to_semantic_exit_code` | 單元 | 預設 | binary 入口將非法 URL 映射為結束碼 2 |
| CLI-T08 | `src/cli/test.rs`／`cli::test::fetch_passes_headed_flag_and_xvfb_takes_precedence` | 單元 | 預設 | `--headed` 傳遞及 `--xvfb` 優先順序 |

P2 邊界案例與實際測試名稱：`cli::test::fetch_validates_scroll_limit_failed_document_and_unwritable_output`、`cli::test::login_help_status_text_and_backend_errors_have_stable_outputs`、`cli::test::markdown_renders_each_article_kind_and_omits_blob_urls`、`cli::test::system_backend_fetches_through_a_fake_fd_pipe_cdp_session`、`cli::test::semantic_error_mappings_cover_each_public_error_category`、`cli::test::status_reports_safe_profile_and_fetch_errors_keep_semantic_codes`、`cli::test::data_directory_precedence_and_platform_names_are_deterministic`、`cli::test::lock_io_failures_are_reported_by_fetch_and_login_without_calling_backend`、`cli::test::login_interrupt_handler_sets_only_the_cooperative_flag`、`cli::test::login_reports_backend_failure_and_returns_when_cooperative_cancel_arrives`、`cli::test::login_lock_contention_returns_without_invoking_the_backend` 與 `test::main_emits_help_and_version_with_success_codes` 涵蓋 CLI 語意分支及純離線假 Chrome 路徑。

CDP 診斷驗收：`cli::test::status_reports_safe_profile_and_fetch_errors_keep_semantic_codes` 驗證 CDP 錯誤 stderr 保留診斷內容並呈現 `EXECUTION_ERROR`，`cli::test::semantic_error_mappings_cover_each_public_error_category` 驗證敏感 token 經遮罩後不外洩。

擷取模式驗收：`cli::test::fetch_passes_headed_flag_and_xvfb_takes_precedence` 驗證 `--headed` 傳至 backend，並確認同時指定 `--xvfb` 時選擇 Xvfb。
