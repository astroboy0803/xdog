# coverage-run 測試規格

## 驗收原則

- 遵循 [SDD 規範](../../../standards/sdd/standard.md)與[專案測試要求](../../../standards/project/testing.md)。
- 測試只使用合成 Cargo 訊息、暫存目錄、fake executable 與 JSON fixtures；不連網、不啟動 Chrome。
- profile 只保留在單次執行暫存目錄，測試後確認清除。

## 測試範圍：設定解析、工具辨識與 profile 執行流程

### CRUN-T01：解析 coverage 設定並拒絕未知／錯誤值

對應規格：[spec.md](spec.md) `CRUN-01`

測試目標：確保必填欄位、門檻範圍、陣列格式與未知鍵錯誤可辨識。

#### Given

- 合法與含錯誤欄位的合成設定文字。

#### When

- 呼叫 `Config::parse`、`parse_string` 與 `parse_string_array`。

#### Then

- 合法欄位準確解析；錯誤引號、陣列、缺欄位、超界門檻與未知鍵均回傳錯誤。

### CRUN-T02：執行成功／失敗子程序並擷取 Cargo artifact

對應規格：[spec.md](spec.md) `CRUN-01`

#### Given

- 合成成功與失敗命令輸出，以及 Cargo JSON artifact 與非 JSON 行。

#### When

- 呼叫命令執行與 artifact 擷取函式。

#### Then

- 子程序失敗包含 stderr 訊息；只接受有 executable 的 Cargo artifact，並可選擇僅取測試 harness。

### CRUN-T03：以 fake 工具完成端到端收集並清除暫存 profile

對應規格：[spec.md](spec.md) `CRUN-01`

#### Given

- 暫存 Cargo、測試執行檔、coverage binary、`llvm-profdata` 與 `llvm-cov` fixture。

#### When

- 呼叫 `execute` 執行收集流程。

#### Then

- 測試與 probe 指令成功、產生報告，且執行後不留下 `*.profraw`／`*.profdata` 暫存目錄。

## 測試實作

### 案例追溯

| 案例 ID | 測試檔案與名稱 | 測試類型 | 執行類別 | 前置資料與失敗控制 | 實際呼叫 | 結果與副作用檢查 | 測試後清理 |
|---|---|---|---|---|---|---|---|
| CRUN-T01 | `src/bin/coverage-run/test.rs`／`test::parses_coverage_settings_and_arrays`、`test::rejects_bad_settings_and_values` | 單元 | 預設 | 合成設定字串 | 設定 parser | 正確欄位與各類錯誤 | 無 |
| CRUN-T02 | `src/bin/coverage-run/test.rs`／`test::command_runner_reports_success_and_failure_output`、`test::extracts_only_cargo_executable_artifacts`、`test::empty_profile_sets_and_missing_matching_tool_are_reported`、`test::report_filter_keeps_only_project_sources_and_rewrites_paths`、`test::test_and_probe_process_selection_runs_known_binaries_and_skips_unknown_ones` | 單元 | 預設 | 暫存命令、artifact、JSON 與 profile | 子程序與解析 helper | 錯誤訊息、正式來源篩選、路徑正規化與缺工具結果正確 | 刪除暫存目錄 |
| CRUN-T03 | `src/bin/coverage-run/test.rs`／`test::orchestrates_instrumented_offline_commands_and_removes_profiles` | 單元 | 預設 | fake Cargo／LLVM shell fixture | `execute` | 報告存在，profiles 清除 | 刪除暫存目錄 |
