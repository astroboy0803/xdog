# 程式與 SDD 索引

查找程式對應的主要規格；格式與維護依[程式與 SDD 索引規範](../standards/sdd/source-index.md)。

計算 SHA-256：在 repo 根目錄執行 `shasum -a 256 <程式路徑>`。

> P0 階段僅完成規格骨架，尚未建立正式 Rust 程式檔；進入 P1 逐案建立 `src/` 檔案後，同步於下表填入實際相對連結與 64 位 SHA-256 雜湊。

| 程式檔案路徑 | SHA-256 | 主要 SDD 文件路徑 |
|---|---|---|
| `src/cdp/mod.rs`（P1 建立） | 待 P1 實作後計算 | [specs/cdp/spec.md](cdp/spec.md) |
| `src/chrome/mod.rs`（P1 建立） | 待 P1 實作後計算 | [specs/chrome/spec.md](chrome/spec.md) |
| `src/x/mod.rs`（P1 建立） | 待 P1 實作後計算 | [specs/x/spec.md](x/spec.md) |
| `src/cli/mod.rs`（P1 建立） | 待 P1 實作後計算 | [specs/cli/spec.md](cli/spec.md) |
| `src/lib.rs`（P1 建立） | 待 P1 實作後計算 | [specs/cli/spec.md](cli/spec.md) |
| `src/main.rs`（P1 建立） | 待 P1 實作後計算 | [specs/cli/spec.md](cli/spec.md) |
| `src/tools/atomic_file.rs`（P1 建立） | 待 P1 實作後計算 | [specs/tools/atomic_file/spec.md](tools/atomic_file/spec.md) |
| `src/tools/file_lock.rs`（P1 建立） | 待 P1 實作後計算 | [specs/tools/file_lock/spec.md](tools/file_lock/spec.md) |
| `src/tools/mod.rs`（P1 建立） | 待 P1 實作後計算 | [specs/tools/atomic_file/spec.md](tools/atomic_file/spec.md) |
