# chrome 使用範例

> 範例僅供理解模組呼叫方式，正式契約以 [spec.md](spec.md) 為準。

```rust
let bin = xdog::chrome::resolve_chrome_binary(None)?;
let profile = xdog::chrome::prepare_profile_dir(&data_dir.join("profile"))?;
let proc = xdog::chrome::spawn_chrome(&xdog::chrome::ChromeConfig::headless(bin, profile))?;
```
