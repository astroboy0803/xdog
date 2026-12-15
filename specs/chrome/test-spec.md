# chrome 測試規格

## 驗收原則

- 遵循 [SDD 規範](../../standards/sdd/standard.md) 與 [專案測試要求](../../standards/project/testing.md)。
- 全部預設案例於暫存目錄以純函式或假子行程腳本離線執行，不啟動真實 Chrome。

## 測試範圍：執行檔解析、隔離 Profile 防護、啟動參數與子行程回收

### CHR-T01：Chrome 路徑解析優先順序與缺失報錯
對應規格：[spec.md](spec.md) `CHR-01`
- **Given**：暫存可執行假 binary 路徑與不存在路徑。
- **When**：分別透過顯式參數、環境變數與無可用路徑呼叫 `resolve_chrome_binary`。
- **Then**：依優先順序回傳正確路徑；皆不存在時回傳 `ChromeError::BinaryNotFound`。

### CHR-T02：拒絕系統預設主力 Chrome Profile 並確保隔離目錄 `0700`
對應規格：[spec.md](spec.md) `CHR-02`
- **Given**：系統預設主力 Chrome 路徑與暫存隔離目錄。
- **When**：呼叫 `prepare_profile_dir`。
- **Then**：主力路徑回傳 `ChromeError::UnsafeProfilePath`；隔離目錄建立為權限 `0700`。

### CHR-T03：啟動參數必含 `--remote-debugging-pipe` 與 `--user-data-dir` 且禁止 TCP 埠
對應規格：[spec.md](spec.md) `CHR-03`
- **Given**：Headless、Xvfb 與 Login 三種 `ChromeConfig`。
- **When**：建構啟動參數陣列。
- **Then**：三種模式皆含獨立 `--user-data-dir`、無 `--remote-debugging-port`；Headless 含 `--remote-debugging-pipe` 與 `--headless=new`。

### CHR-T04：假子行程透過 FD 3/4 通訊且 Drop 時完整回收無殘留
對應規格：[spec.md](spec.md) `CHR-03`、`CHR-04`
- **Given**：一個讀寫 FD 3/4 的極簡假子行程腳本。
- **When**：呼叫 `spawn_chrome` 交換一幀後 drop `ChromeProcess`。
- **Then**：FD 3/4 正常讀寫，drop 後子行程確實退出回收。

## 測試實作

### 案例追溯（P1 實作後同步實際測試名稱）

| 案例 ID | 預定測試位置（P1 建立） | 測試類型 | 執行類別 | 前置資料與失敗控制 | 實際呼叫 | 結果與副作用檢查 | 測試後清理 |
|---|---|---|---|---|---|---|---|
| CHR-T01 | `src/chrome/test.rs`／`chrome::test::resolve_binary_precedence_and_not_found` | 單元 | 預設 | 暫存假檔 | `resolve_chrome_binary` | 優先順序與錯誤正確 | 自動清除暫存目錄 |
| CHR-T02 | `src/chrome/test.rs`／`chrome::test::prepare_profile_enforces_0700_and_blocks_default` | 單元 | 預設 | 暫存目錄＋預設路徑 | `prepare_profile_dir` | `0700` 權限且拒絕主力路徑 | 自動清除暫存目錄 |
| CHR-T03 | `src/chrome/test.rs`／`chrome::test::launch_args_enforce_pipe_and_no_tcp_port` | 單元 | 預設 | 三種 `ChromeConfig` | 參數建構函式 | 必含 pipe／獨立 dir、無 port | 無 |
| CHR-T04 | `src/chrome/test.rs`／`chrome::test::spawn_fd_pipe_and_reap_on_drop` | 單元 | 預設 | 假 FD 3/4 腳本 | `spawn_chrome`, `Drop` | 管線可通且子行程乾淨回收 | 自動清除暫存目錄 |

P2 邊界案例：`chrome::test::xvfb_wrapper_launches_the_supplied_fake_binary_and_preserves_fd_pipe`、`chrome::test::failed_child_spawn_closes_the_session_and_drop_is_idempotent`、`chrome::test::xvfb_login_builds_the_temporary_bridge_without_connecting_to_external_services` 與 `chrome::test::shutdown_terminates_a_still_running_fixture_child_and_its_group` 驗證顯式 binary 優先、Xvfb 啟動錯誤及安全回收。
