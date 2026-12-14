# cli 使用範例

> 範例僅供理解操作方式，正式契約以 [spec.md](spec.md) 為準。

## 首次登入（使用者親手完成登入與 2FA）

```bash
# macOS：開啟隔離專用 Profile 的原版 Chrome 視窗
xdog login

# 無頭 Linux VPS（OCI）：啟動僅綁 127.0.0.1 的臨時 xvfb+noVNC，搭配本機 SSH 隧道登入
xdog login --xvfb
```

## 抓取單篇／長文／X Article／Thread

```bash
# 預設輸出精簡 Markdown（含 completeness 完整度摘要）
xdog fetch "https://x.com/example/status/1234567890"

# 輸出結構化 JSON 並以原子寫入落盤（0600）
xdog fetch "https://x.com/example/status/1234567890" --format json --out /tmp/post.json

# 嚴格模式：若內容僅部分抓到（partial）回傳非零結束碼 10
xdog fetch "https://x.com/example/status/1234567890" --fail-on-partial
```

## 離線檢查環境與冷卻狀態

```bash
xdog status --format json
```
