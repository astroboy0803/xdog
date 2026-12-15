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

## 案例追溯（P1 實作後同步實際測試名稱）

| 案例 ID | 預定測試位置（P1 建立） | 測試類型 | 執行類別 | 驗證重點 |
|---|---|---|---|---|
| CLI-T01 | `src/cli/test.rs`／`cli::test::fetch_rejects_invalid_url_without_backend` | 單元 | 預設 | 結束碼 2、後端未呼叫 |
| CLI-T02 | `src/cli/test.rs`／`cli::test::fetch_outputs_md_json_and_atomic_file` | 單元 | 預設 | 來源／標題／內容／圖影網址與 `0600` 檔案 |
| CLI-T03 | `src/cli/test.rs`／`cli::test::exit_codes_for_partial_failed_and_safety_errors` | 單元 | 預設 | 結束碼 0/11/12/13/14 精確 |
| CLI-T04 | `src/cli/test.rs`／`cli::test::lock_busy_returns_immediately_without_queue` | 單元 | 預設 | 結束碼 15 立即返回 |
| CLI-T05 | `src/cli/test.rs`／`cli::test::status_offline_reports_profile_permission_warning` | 單元 | 預設 | 離線回報警告且零網路呼叫 |
