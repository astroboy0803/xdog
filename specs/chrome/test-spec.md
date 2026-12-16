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

### CHR-T03：Headless／Headed／Xvfb 擷取模式必含 pipe；Login 模式只帶乾淨登入視窗參數
對應規格：[spec.md](spec.md) `CHR-03`
- **Given**：Headless、Headed、Xvfb 與 Login 四種 `ChromeConfig`。
- **When**：建構啟動參數陣列。
- **Then**：擷取模式皆含獨立 `--user-data-dir`、`--remote-debugging-pipe`、`--disable-sync` 且無 `--remote-debugging-port`；只有 Headless 含 `--headless=new`；Headed 不覆寫 UA；Login 不含 remote debugging、`--disable-sync` 或 headless 旗標。

### CHR-T04：假子行程透過 FD 3/4 通訊且 Drop 時完整回收無殘留
對應規格：[spec.md](spec.md) `CHR-03`、`CHR-04`
- **Given**：一個讀寫 FD 3/4 的極簡假子行程腳本。
- **When**：呼叫 `spawn_chrome` 交換一幀後 drop `ChromeProcess`。
- **Then**：FD 3/4 正常讀寫，drop 後子行程確實退出回收。

### CHR-T05：Login 以乾淨原版 Chrome 啟動且不建立 CDP 管線
對應規格：[spec.md](spec.md) `CHR-03`、`CHR-04`
- **Given**：暫存目錄中的假 Chrome 腳本與隔離 Profile。
- **When**：以 `ChromeMode::Login` 和登入網址呼叫 `spawn_chrome`。
- **Then**：Chrome 只收到指定的三個隔離／首次執行旗標與登入網址，`ChromeProcess` 的 FD 3/4 欄位皆為 `None`，且子行程可正常回收。

## 測試實作

### 案例追溯（P1 實作後同步實際測試名稱）

| 案例 ID | 預定測試位置（P1 建立） | 測試類型 | 執行類別 | 前置資料與失敗控制 | 實際呼叫 | 結果與副作用檢查 | 測試後清理 |
|---|---|---|---|---|---|---|---|
| CHR-T01 | `src/chrome/test.rs`／`chrome::test::resolve_binary_precedence_and_not_found` | 單元 | 預設 | 暫存假檔 | `resolve_chrome_binary` | 優先順序與錯誤正確 | 自動清除暫存目錄 |
| CHR-T02 | `src/chrome/test.rs`／`chrome::test::prepare_profile_enforces_0700_and_blocks_default` | 單元 | 預設 | 暫存目錄＋預設路徑 | `prepare_profile_dir` | `0700` 權限且拒絕主力路徑 | 自動清除暫存目錄 |
| CHR-T03 | `src/chrome/test.rs`／`chrome::test::launch_args_enforce_pipe_and_no_tcp_port` | 單元 | 預設 | 三種 `ChromeConfig` | 參數建構函式 | Headless／Xvfb 必含 pipe；Login 僅有乾淨登入參數；全模式無 port | 無 |
| CHR-T04 | `src/chrome/test.rs`／`chrome::test::spawn_fd_pipe_and_reap_on_drop` | 單元 | 預設 | Headless 假 FD 3/4 腳本 | `spawn_chrome`, `Drop` | 管線可通且子行程乾淨回收 | 自動清除暫存目錄 |
| CHR-T05 | `src/chrome/test.rs`／`chrome::test::login_mode_spawns_clean_chrome_without_cdp_file_descriptors` | 單元 | 預設 | Login 假 Chrome 腳本與參數記錄檔 | `spawn_chrome`, `Drop` | 三個必要旗標與登入 URL 正確，無 debugging 旗標且 FD 3/4 為 `None` | 自動清除暫存目錄 |
| CHR-T06 | `src/chrome/test.rs`／`chrome::test::headed_mode_spawns_original_chrome_with_fd_pipe` | 單元 | 預設 | Headed 假 Chrome 腳本 | `spawn_chrome`, FD 4 | 原版有頭模式可啟動並透過 FD 4 傳送資料 | 自動清除暫存目錄 |

P2 邊界案例：`chrome::test::xvfb_wrapper_launches_the_supplied_fake_binary_and_preserves_fd_pipe`、`chrome::test::failed_child_spawn_closes_the_session_and_drop_is_idempotent`、`chrome::test::xvfb_login_builds_the_temporary_bridge_without_connecting_to_external_services` 與 `chrome::test::shutdown_terminates_a_still_running_fixture_child_and_its_group` 驗證顯式 binary 優先、Xvfb 啟動錯誤及安全回收。
