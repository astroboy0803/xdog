# coverage-gate 規格

## 摘要

`coverage-gate` 讀取共用 coverage 設定與 LLVM JSON 報告，列出 `src/` 每個正式 Rust 檔的 Line coverage，並以每檔門檻獨立判定成功或失敗。

## 職責與邊界

本目標負責：

- 遞迴盤點設定來源目錄中的正式 `.rs` 檔。
- 排除獨立 `test.rs` 與設定明列的測試目錄。
- 報告缺漏或未量到的正式檔不得以其他檔案覆蓋率抵銷。

本目標不負責：

- 建置或執行測試；由 `coverage-run` 負責。
- 對執行期無可執行敘述的純模組宣告檔製造虛構程式碼行。

## 使用情境

| 使用者或呼叫端 | 使用時機 | 要完成的結果 |
|---|---|---|
| 開發者／CI | Coverage JSON 已產生 | 列出逐檔數據並依 90% 門檻回傳結束碼 |

## 依賴與前置條件

| 依賴或條件 | 用途 | 無法使用時的結果 |
|---|---|---|
| `config/coverage.toml` | 設定來源、門檻與報告位置 | 回傳非零並輸出錯誤 |
| LLVM JSON coverage report | 提供每檔可執行行數與命中行數 | 缺檔、格式錯誤或欄位缺漏視為失敗 |

## 引用方式

| 項目 | 內容 |
|---|---|
| 封裝形式 | Cargo binary `coverage-gate` |
| 加入方式 | `Cargo.toml` 的 `[[bin]]` 項目 |
| 引用方式 | 在 repo 根目錄執行 `cargo run --locked --bin coverage-gate`；其他呼叫方式見[使用範例](examples.md) |

## 公開介面

### `cargo run --locked --bin coverage-gate [CONFIG]`

未提供 `CONFIG` 時使用 `config/coverage.toml`。

#### 輸出

| 型別或結果 | 說明 |
|---|---|
| 標準輸出 | 每檔顯示百分比、命中／可執行行數與來源路徑 |
| 結束碼 | 所有檔案達門檻為 `0`；資料錯誤、報告缺檔或有檔案低於門檻為 `1` |

#### 失敗

| 情境 | 穩定錯誤或結果 |
|---|---|
| 門檻未達 | 仍列出逐檔量測結果；stderr 說明低於門檻，結束碼 `1` |
| 報告缺檔、格式錯誤或缺少行數欄位 | stderr 顯示 `coverage-gate:` 與錯誤原因，結束碼 `1` |

## 行為規格

### 公開行為

#### CGATE-01：逐檔 Line coverage 判定

適用條件：

- coverage JSON 與設定檔可讀。

輸入或觸發：

- 執行 gate，可選擇另一份設定檔。

行為規則：

- 對設定來源目錄遞迴列出 `.rs` 檔，排除獨立 `test.rs`；`tests/` 不在 `src/` 來源根目錄內。
- 每個可量測來源檔都必須存在於 report，並具有有效的 `count` 與 `covered` 行數。
- 每檔以 `covered / count * 100` 比較設定門檻；零可執行行的模組宣告檔以 `0/0` 顯示為 `100.00%`，不虛增可執行行數。
- 對所有納入檔逐一列印結果；任何缺檔或低於門檻即回傳 `1`。

輸出與副作用：

- 不修改來源、設定或 report。

失敗或禁止行為：

- 不得使用整體平均抵銷單檔不足。
- 不得把缺少 coverage 的可執行來源視為通過。

## 實作設計

### 實作位置與執行平台

| 項目 | 內容 |
|---|---|
| 程式位置 | `src/bin/coverage-gate.rs`；單元測試位於 `src/bin/coverage-gate/test.rs` |
| 執行平台與必要能力 | 支援 macOS 與 Linux；只使用 Rust 標準函式庫及既有 `serde_json` |

### 測試接點

| 要控制的條件 | 接點或替代介面 | 正式環境限制 |
|---|---|---|
| Source inventory 與 coverage report | 暫存 Rust 檔及合成 LLVM JSON | 正式流程掃描設定指定的 `src/`，不忽略未測檔 |
