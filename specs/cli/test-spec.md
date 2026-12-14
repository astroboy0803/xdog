# cli 測試規格

## 驗收原則

- 遵循 [SDD 規範](../../standards/sdd/standard.md) 與 [專案測試要求](../../standards/project/testing.md)。
- 全部預設案例使用暫存目錄與假 `FetchBackend` 離線執行。

## 測試範圍：子指令、節流閘門、輸出格式與穩定結束碼

### CLI-T01：無效網址立即以結束碼 2 失敗且不碰鎖或後端
對應規格：[spec.md](spec.md) `CLI-02`、`CLI-03`
- **Given**：暫存 `data_dir` 與記錄呼叫次數的假後端。
- **When**：執行 `xdog fetch https://example.com/status/1`。
- **Then**：結束碼為 `2`，後端呼叫次數為 `0`，未建立 `throttle.json`。

### CLI-T02：正常抓取輸出 Markdown／JSON 與 `--out` 原子落盤
對應規格：[spec.md](spec.md) `CLI-02`
- **Given**：假後端回傳 `completeness == Full` 的 `XDocument`。
- **When**：分別以 `--format md`、`--format json` 與 `--out <tmp>/post.md` 執行 `fetch`。
- **Then**：結束碼 `0`；Markdown 含來源與完整度標頭；JSON 可反序列化還原；`post.md` 權限為 `0600`。

### CLI-T03：`Partial` 與 `--fail-on-partial` 及風控錯誤碼映射
對應規格：[spec.md](spec.md) `CLI-03`
- **Given**：假後端分別回傳 `Partial`、`Failed`、`AuthRequired`、`ChallengeDetected`、`RateLimited`。
- **When**：執行 `fetch`（含與不含 `--fail-on-partial`）。
- **Then**：結束碼精確對應 `0`／`10`／`11`／`12`／`13`／`14`，且 stderr 含對應固定診斷碼。

### CLI-T04：全域最小請求間隔節流與獨佔鎖衝突
對應規格：[spec.md](spec.md) `CLI-02`、`CLI-03`
- **Given**：已寫入近期時間戳的 `throttle.json` 與假時鐘；另備一組預先持有 `lock` 的情境。
- **When**：以 `--min-interval-secs 15` 執行 `fetch`。
- **Then**：未滿間隔時觸發對應等待秒數並更新時間戳；鎖已被持有時立即回傳結束碼 `15`（`LOCK_BUSY`）。

### CLI-T05：`xdog status` 純離線回報環境與權限警告
對應規格：[spec.md](spec.md) `CLI-04`
- **Given**：暫存 `data_dir` 內含權限不安全（`0755`）的 `profile/` 目錄。
- **When**：執行 `xdog status --format json`。
- **Then**：結束碼 `0`，JSON 明確回報權限警告、節流狀態，且完全未呼叫任何網路或瀏覽器後端。

## 測試實作

### 案例追溯（P1 實作後同步實際測試名稱）

| 案例 ID | 預定測試位置（P1 建立） | 測試類型 | 執行類別 | 前置資料與失敗控制 | 實際呼叫 | 結果與副作用檢查 | 測試後清理 |
|---|---|---|---|---|---|---|---|
| CLI-T01 | `src/cli/test.rs`／`cli::test::fetch_rejects_invalid_url_without_backend` | 單元 | 預設 | 暫存目錄＋假後端 | `cli::run` | 結束碼 2、後端未呼叫 | 自動清除暫存目錄 |
| CLI-T02 | `src/cli/test.rs`／`cli::test::fetch_outputs_md_json_and_atomic_file` | 單元 | 預設 | 假後端 `Full` | `cli::run` | 輸出與 `0600` 檔案正確 | 自動清除暫存目錄 |
| CLI-T03 | `src/cli/test.rs`／`cli::test::exit_codes_for_partial_failed_and_safety_errors` | 單元 | 預設 | 各種錯誤模擬 | `cli::run` | 結束碼 0/10/11/12/13/14 精確 | 自動清除暫存目錄 |
| CLI-T04 | `src/cli/test.rs`／`cli::test::throttle_interval_and_lock_busy` | 單元 | 預設 | 假時鐘＋預先持鎖 | `cli::run` | 節流等待與結束碼 15 正確 | 自動清除暫存目錄 |
| CLI-T05 | `src/cli/test.rs`／`cli::test::status_offline_reports_profile_permission_warning` | 單元 | 預設 | `0755` 假 Profile | `cli::run` | 離線回報警告且零網路呼叫 | 自動清除暫存目錄 |
