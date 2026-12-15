# 程式與 SDD 索引

查找正式程式對應的主要規格，依[程式與 SDD 索引規範](../standards/sdd/source-index.md)維護。

計算 SHA-256：在 repo 根目錄執行 `shasum -a 256 <程式路徑>`。

| 程式檔案路徑 | SHA-256 | 主要 SDD 文件路徑 |
|---|---|---|
| [`src/bin/coverage-run.rs`](../src/bin/coverage-run.rs) | `a515ea122a78450987d94f9435e5b36f5cc834ac16796ce55fbdee7b8b08a1e7` | [specs/bin/coverage-run/spec.md](bin/coverage-run/spec.md) |
| [`src/bin/coverage-gate.rs`](../src/bin/coverage-gate.rs) | `99e9b5226aee02f65ce4a6e3acb4a3a7daffc5e62f8cfac1d9a9f5cc80326553` | [specs/bin/coverage-gate/spec.md](bin/coverage-gate/spec.md) |
| [`src/cdp/mod.rs`](../src/cdp/mod.rs) | `9c647f66c6d38d3aa2660ae962c70ef914f10cc3c2d9df9e4330aacdbd677fc6` | [specs/cdp/spec.md](cdp/spec.md) |
| [`src/chrome/mod.rs`](../src/chrome/mod.rs) | `dbce39bdf857953f10241ecc231270034111e8d6d5795f5a2bfc4bda2cd5058d` | [specs/chrome/spec.md](chrome/spec.md) |
| [`src/x/mod.rs`](../src/x/mod.rs) | `699ade77127da0207a71e7dd9613929f64b81a0a4f616430b6f9ce26b6f93bca` | [specs/x/spec.md](x/spec.md) |
| [`src/cli/mod.rs`](../src/cli/mod.rs) | `c55dbc6c119cbc6202048397381a0edc95d3ec336266d2ca5558c766dcdb8ea0` | [specs/cli/spec.md](cli/spec.md) |
| [`src/lib.rs`](../src/lib.rs) | `22fa6c43821a8a73cabbf19a2cff07ab307bb8ebfc816df32978d6a8a43e7d38` | [specs/cli/spec.md](cli/spec.md) |
| [`src/main.rs`](../src/main.rs) | `246bfca8c9e293b2b3cde960a9f081de3955dd382edd02e4d2c840a0dfee547d` | [specs/cli/spec.md](cli/spec.md) |
| [`src/tools/atomic_file.rs`](../src/tools/atomic_file.rs) | `4ced3590ec9ce7cfbf1c9cdcf63baaa90de6494a0df9b3542bb3ec3105a83db9` | [specs/tools/atomic_file/spec.md](tools/atomic_file/spec.md) |
| [`src/tools/file_lock.rs`](../src/tools/file_lock.rs) | `5309ad5a6752165d26203953f238050c61240c2a9e779a5ebeceb0bb9f90480c` | [specs/tools/file_lock/spec.md](tools/file_lock/spec.md) |
| [`src/tools/mod.rs`](../src/tools/mod.rs) | `ba92260e0adf0f46702e59f0cfd884d8ca6cf39690027011184c1728353fcb0e` | [specs/tools/atomic_file/spec.md](tools/atomic_file/spec.md) |
