# file_lock 測試規格

## 驗收原則

- 遵循 [SDD 規範](../../../standards/sdd/standard.md) 與 [專案測試要求](../../../standards/project/testing.md)。

## BDD 案例

### FL-T01：獨佔鎖衝突回傳 Busy 且 Drop 後可重新取得
對應規格：[spec.md](spec.md) `FL-01`
- **Given**：暫存目錄內的鎖檔路徑。
- **When**：第一次呼叫 `try_acquire` 成功後不釋放，立刻進行第二次 `try_acquire`；隨後 drop 第一個鎖並進行第三次 `try_acquire`。
- **Then**：第二次回傳 `LockError::Busy`，第三次成功取得鎖。

## 案例追溯（P1 實作後同步實際測試名稱）

| 案例 ID | 預定測試位置（P1 建立） | 測試類型 | 執行類別 | 前置資料與失敗控制 | 實際呼叫 | 結果與副作用檢查 | 測試後清理 |
|---|---|---|---|---|---|---|---|
| FL-T01 | `src/tools/file_lock/test.rs`／`tools::file_lock::test::try_acquire_exclusive_and_release_on_drop` | 單元 | 預設 | 暫存目錄鎖檔 | `FileLock::try_acquire` | 衝突回 `Busy`、Drop 後可重取 | 自動清除暫存目錄 |

補充錯誤路徑測試：`tools::file_lock::test::lock_creation_reports_io_errors_and_formats_busy_error` 驗證不可建立鎖檔時回報 I/O 錯誤及 Busy 診斷格式。
