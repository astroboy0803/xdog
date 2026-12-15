# coverage-run 使用範例

## 使用原則

- 從 repo 根目錄執行；需要的路徑以示意值表示。
- 預設流程只執行離線測試與 binary probe。

## Coverage 收集

### 依專案設定產生報告

說明：

執行 `config/coverage.toml` 指定的逐檔量測範圍。

規格依據：

- `CRUN-01`

前置條件：

- Cargo、Rust 編譯器及版本相符的 LLVM coverage 工具已可用。

操作方式：

```sh
cargo run --locked --bin coverage-run
```

預期結果：

- 結束碼為 `0`，coverage JSON 寫入 `target/coverage/report.json`。

## 組合使用

### 產生報告並檢查逐檔門檻

規格依據：

- `CRUN-01`
- [`coverage-gate`](../coverage-gate/spec.md) `CGATE-01`

前置條件：

- 收集程序成功完成。

操作方式：

```sh
cargo run --locked --bin coverage-run
cargo run --locked --bin coverage-gate
```

預期結果：

- 報告列出每個納入來源檔的 Line coverage；所有檔案達門檻時 gate 回傳 `0`。
