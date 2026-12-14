# file_lock 使用範例

```rust
let _guard = xdog::tools::file_lock::FileLock::try_acquire(&data_dir.join("lock"))?;
```
