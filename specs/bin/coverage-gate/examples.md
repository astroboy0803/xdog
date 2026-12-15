# coverage-gate 使用範例

## 使用原則

- 從 repo 根目錄執行。
- Gate 使用 `config/coverage.toml` 指定的報告與逐檔門檻。

## 逐檔判定

### 檢查已產生的 coverage report

說明：

確認每個正式 `src/` 檔案是否都達逐檔門檻。

規格依據：

- `CGATE-01`

前置條件：

- 已執行 `coverage-run`。

操作方式：

```sh
cargo run --locked --bin coverage-gate
```

預期結果：

- 每個來源檔都列出 `covered/total` 與百分比；有檔案低於門檻時結束碼為 `1`。
