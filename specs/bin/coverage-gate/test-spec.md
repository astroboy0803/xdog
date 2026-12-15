# coverage-gate 測試規格

## 驗收原則

- 遵循 [SDD 規範](../../../standards/sdd/standard.md)與[專案測試要求](../../../standards/project/testing.md)。
- 只使用暫存目錄及合成 JSON，不依賴 coverage 產物、網路或 Chrome。

## 測試範圍：source inventory、JSON 行數與逐檔門檻

### CGATE-T01：設定門檻與必要欄位驗證

對應規格：[spec.md](spec.md) `CGATE-01`

#### Given

- 合法、缺欄位與超界門檻的設定文字。

#### When

- 呼叫 `Config::parse`。

#### Then

- 合法設定解析成功；錯誤設定明確拒絕。

### CGATE-T02：列舉正式來源並處理缺檔、零行與錯誤報告

對應規格：[spec.md](spec.md) `CGATE-01`

#### Given

- 同時含正式 Rust 檔、獨立 `test.rs` 與純模組宣告的暫存來源樹。

#### When

- 使用合成 JSON 產生 coverage findings。

#### Then

- 只列正式來源；缺報告檔或必要欄位會失敗；純模組宣告檔以 `0/0` 呈現。

### CGATE-T03：以每檔而非平均值判定門檻

對應規格：[spec.md](spec.md) `CGATE-01`

#### Given

- 一組剛達標檔案，以及另一組含單檔不足的 findings。

#### When

- 呼叫 `evaluate`。

#### Then

- 達標檔案通過；任一檔低於門檻或清單為空時失敗。

## 測試實作

### 案例追溯

| 案例 ID | 測試檔案與名稱 | 測試類型 | 執行類別 | 前置資料與失敗控制 | 實際呼叫 | 結果與副作用檢查 | 測試後清理 |
|---|---|---|---|---|---|---|---|
| CGATE-T01 | `src/bin/coverage-gate/test.rs`／`test::parses_configuration_and_enforces_threshold_bounds` | 單元 | 預設 | 合成設定 | `Config::parse` | 欄位及門檻錯誤正確 | 無 |
| CGATE-T02 | `src/bin/coverage-gate/test.rs`／`test::enumerates_formal_rust_sources_and_fails_missing_or_low_coverage`、`test::source_inventory_excludes_only_test_files_and_recognizes_module_only_files`、`test::malformed_report_shapes_and_zero_line_entries_are_handled_explicitly`、`test::gate_reads_synthetic_reports_and_returns_results_or_threshold_failure` | 單元 | 預設 | 暫存來源與合成 JSON | Inventory、report parser、`run_gate` | 排除規則、缺欄位、零行與錯誤格式正確 | 移除暫存目錄 |
| CGATE-T03 | `src/bin/coverage-gate/test.rs`／`test::accepts_each_file_at_threshold_without_averaging`、`test::gate_reads_synthetic_reports_and_returns_results_or_threshold_failure` | 單元 | 預設 | 多檔門檻資料 | `evaluate` | 單檔低於門檻即失敗 | 無 |
