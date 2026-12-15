# 程式與 SDD 索引

查找正式程式對應的主要規格，依[程式與 SDD 索引規範](../standards/sdd/source-index.md)維護。

計算 SHA-256：在 repo 根目錄執行 `shasum -a 256 <程式路徑>`。

| 程式檔案路徑 | SHA-256 | 主要 SDD 文件路徑 |
|---|---|---|
| [`src/cdp/mod.rs`](../src/cdp/mod.rs) | `9c647f66c6d38d3aa2660ae962c70ef914f10cc3c2d9df9e4330aacdbd677fc6` | [specs/cdp/spec.md](cdp/spec.md) |
| [`src/chrome/mod.rs`](../src/chrome/mod.rs) | `1065dfde22b79ce4619faeb0a7f8b7d7b00f91c97ab911365adb27d4d362bf32` | [specs/chrome/spec.md](chrome/spec.md) |
| [`src/x/mod.rs`](../src/x/mod.rs) | `fa83a1a1f4a1087cd710eb9401d7e23330790d1fef2c4cfd37e27a6705ec0d6b` | [specs/x/spec.md](x/spec.md) |
| [`src/cli/mod.rs`](../src/cli/mod.rs) | `cda28c3f523a17013e69644f2b060e1f32959a2b8eb88eac47d01f3e7ae36bd8` | [specs/cli/spec.md](cli/spec.md) |
| [`src/lib.rs`](../src/lib.rs) | `22fa6c43821a8a73cabbf19a2cff07ab307bb8ebfc816df32978d6a8a43e7d38` | [specs/cli/spec.md](cli/spec.md) |
| [`src/main.rs`](../src/main.rs) | `cd70074f3f960d5b057c21c487072e1ee290170f20de26404c8cd5963a13e4db` | [specs/cli/spec.md](cli/spec.md) |
| [`src/tools/atomic_file.rs`](../src/tools/atomic_file.rs) | `4ced3590ec9ce7cfbf1c9cdcf63baaa90de6494a0df9b3542bb3ec3105a83db9` | [specs/tools/atomic_file/spec.md](tools/atomic_file/spec.md) |
| [`src/tools/file_lock.rs`](../src/tools/file_lock.rs) | `d65c876bb2576517842378fc94911c458883140c37b911d2295ad47106a3edbd` | [specs/tools/file_lock/spec.md](tools/file_lock/spec.md) |
| [`src/tools/mod.rs`](../src/tools/mod.rs) | `ba92260e0adf0f46702e59f0cfd884d8ca6cf39690027011184c1728353fcb0e` | [specs/tools/atomic_file/spec.md](tools/atomic_file/spec.md) |
