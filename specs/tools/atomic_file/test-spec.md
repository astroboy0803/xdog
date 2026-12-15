# atomic_file 測試規格

## 驗收原則

- 遵循 [SDD 規範](../../../standards/sdd/standard.md) 與 [專案測試要求](../../../standards/project/testing.md)。

`src/tools/mod.rs` 僅宣告並匯出工具模組，沒有獨立執行行為；原子寫入行為由本檔案例驗證。

## BDD 案例

### AF-T01：原子寫入建立 `0600` 檔案且覆蓋不留殘檔
對應規格：[spec.md](spec.md) `AF-01`
- **Given**：暫存目錄與既有檔案。
- **When**：呼叫 `write_atomic_0600` 兩次寫入不同內容。
- **Then**：目標檔案內容為最新位元組、權限為 `0600`，目錄內無殘留臨時檔。

## 案例追溯（P1 實作後同步實際測試名稱）

| 案例 ID | 預定測試位置（P1 建立） | 測試類型 | 執行類別 | 前置資料與失敗控制 | 實際呼叫 | 結果與副作用檢查 | 測試後清理 |
|---|---|---|---|---|---|---|---|
| AF-T01 | `src/tools/atomic_file/test.rs`／`tools::atomic_file::test::write_atomic_0600_replaces_and_sets_mode` | 單元 | 預設 | 暫存目錄 | `write_atomic_0600` | 內容、權限 `0600` 與無殘檔 | 自動清除暫存目錄 |

補充錯誤路徑測試：`tools::atomic_file::test::reports_parent_and_rename_failures_without_leaving_temporary_files`、`tools::atomic_file::test::writes_in_current_directory_when_destination_has_no_parent_component` 與 `tools::atomic_file::test::retries_name_collisions_and_stops_after_bounded_attempts` 使用暫存檔案系統驗證失敗清理、相對路徑及有界重試。
