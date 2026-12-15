# coverage-run 規格

## 摘要

`coverage-run` 依共用設定編譯並執行離線測試、正式 binary probe，使用與 Rust 編譯器 LLVM 版本相同的工具合併 profile，並輸出 LLVM coverage JSON，供逐檔門檻判定。

## 職責與邊界

本目標負責：

- 依 `config/coverage.toml` 設定量測 `src/` 下正式 Rust 檔案。
- 以 `--locked` 執行測試與 binary 建置，收集各測試程序與 probe 的資料。
- 暫存 profile、產出報告並在成功或失敗後移除暫存資料。

本目標不負責：

- 安裝 Rust、LLVM 或其他工具。
- 啟動真實 Chrome、連網或執行需登入的測試。
- 判定逐檔門檻；該責任由 `coverage-gate` 負責。

## 使用情境

| 使用者或呼叫端 | 使用時機 | 要完成的結果 |
|---|---|---|
| 開發者／CI | 需要產生 coverage 報告時 | 執行離線測試與 probe，輸出設定指定的 JSON 報告 |

## 依賴與前置條件

| 依賴或條件 | 用途 | 無法使用時的結果 |
|---|---|---|
| Rust Cargo 與版控中的 `Cargo.lock` | `--locked` 建置並執行測試 | 回傳非零並顯示子程序錯誤 |
| `llvm-profdata`、`llvm-cov` | 合併 profile 並輸出 coverage JSON | 只接受與 `rustc --version --verbose` LLVM 版本相符的工具；缺少時回傳非零 |
| `config/coverage.toml` | 設定來源根目錄、納入／排除範圍、門檻與報告位置 | 格式錯誤或必要設定缺漏時回傳非零 |

## 引用方式

| 項目 | 內容 |
|---|---|
| 封裝形式 | Cargo binary `coverage-run` |
| 加入方式 | `Cargo.toml` 的 `[[bin]]` 項目 |
| 引用方式 | 在 repo 根目錄執行 `cargo run --locked --bin coverage-run`；其他呼叫方式見[使用範例](examples.md) |

## 公開介面

### `cargo run --locked --bin coverage-run [CONFIG]`

編譯並執行離線 coverage 收集流程。未提供 `CONFIG` 時使用 `config/coverage.toml`。

#### 輸出

| 型別或結果 | 說明 |
|---|---|
| JSON 檔案 | 只含 `src/` 正式檔 repo 相對路徑與逐檔行數摘要的 coverage 報告，寫入設定中的 `report` 路徑 |
| 結束碼 | 成功為 `0`；設定、工具、子程序或 profile 失敗為 `1` |

#### 失敗

| 情境 | 穩定錯誤或結果 |
|---|---|
| 設定、Cargo、LLVM 工具或 coverage 匯出失敗 | stderr 顯示 `coverage-run:` 與錯誤原因，結束碼 `1` |

## 資料契約

### `config/coverage.toml`

| 欄位 | 型別 | 必要性 | 限制 | 說明 |
|---|---|---|---|---|
| `source_root` | 字串 | 必要 | 來源目錄 | `src` |
| `include` | 字串陣列 | 必要 | 正式 Rust 檔案 glob | `src/**/*.rs` |
| `exclude` | 字串陣列 | 必要 | 獨立測試檔與整合測試範圍 | `src/**/test.rs`、`tests/**` |
| `line_threshold` | 數值 | 必要 | 0–100 | 逐檔 Line coverage 門檻，預設設定為 `90.0` |
| `report` | 字串 | 必要 | repo 相對路徑 | Coverage JSON 輸出位置 |

## 行為規格

### 公開行為

#### CRUN-01：離線建置與執行

適用條件：

- Cargo、Rust 編譯器與相符版本的 LLVM coverage 工具可用。

輸入或觸發：

- 執行 `coverage-run`，可選擇另一份符合本契約的設定檔。

行為規則：

- 執行 Cargo 子程序時一律帶 `--locked`。
- 以 `-C instrument-coverage` 建置測試目標與 binary，依序執行測試 harness 與無網路 probe。
- 以 `LLVM_PROFILE_FILE` 將各程序資料隔離至唯一暫存目錄。
- 只輸出逐檔行數摘要與 repo 相對來源路徑，不保留 LLVM 函式清單中的絕對路徑或依賴套件資料。
- 先產生報告，再以實際 coverage binary 執行 gate 路徑；其執行 profile 併入最後報告。
- 不啟動真實 Chrome，也不連線外部服務。

輸出與副作用：

- 寫入設定指定的 JSON 報告。
- 暫存目錄在成功與失敗後皆清除；報告保留供 gate 與 CI 使用。

失敗或禁止行為：

- 不修改 Cargo 依賴或 `Cargo.lock`。
- 不接受與 Rust 編譯器 LLVM 版本不相符的 `llvm-profdata`／`llvm-cov`。
- 任何測試、建置、profile 合併或匯出失敗均回傳非零。

## 實作設計

### 實作位置與執行平台

| 項目 | 內容 |
|---|---|
| 程式位置 | `src/bin/coverage-run.rs`；單元測試位於 `src/bin/coverage-run/test.rs` |
| 執行平台與必要能力 | 支援 macOS 與 Linux；需要 Cargo、`rustc`、與其 LLVM 版本相符的 `llvm-profdata` 及 `llvm-cov` |

### 測試接點

| 要控制的條件 | 接點或替代介面 | 正式環境限制 |
|---|---|---|
| Cargo、LLVM 工具與 instrumented 執行檔 | 單元測試注入暫存 shell fixture，輸出合成 Cargo artifact JSON 與 profile 檔 | 正式流程仍以 Cargo 與相符 LLVM 工具執行 |
