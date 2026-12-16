# cli 使用範例

> 範例僅供理解操作方式，正式契約以 [spec.md](spec.md) 為準。

## 首次登入（支援獨立 `--data-dir` 雙帳號隔離）

```bash
# macOS：開啟隔離專用 Profile 的原版 Chrome 視窗
xdog login

# 無頭 Linux 伺服器（建議登入次要抓取帳號）：啟動僅綁 127.0.0.1 的臨時 xvfb+noVNC，搭配本機 SSH 隧道登入
xdog login --xvfb --data-dir ~/.local/share/xdog-fetcher
```

## 抓取單篇／長文／X Article／Quote／Thread（收到即抓、抓完即結束）

```bash
# macOS 推薦（零指紋／零 UA 偽裝）：以原版有頭 Chrome 抓取並輸出精簡 Markdown
xdog fetch "https://x.com/example/status/1234567890" --headed

# 無頭 Linux 伺服器推薦：透過虛擬顯示器執行原版 Chrome 並指定次要帳號目錄
xdog fetch "https://x.com/example/status/1234567890" --xvfb --data-dir ~/.local/share/xdog-fetcher

# 輸出結構化 JSON（含機器可讀完整度帳本）並以原子寫入落盤（0600）
xdog fetch "https://x.com/example/status/1234567890" --headed --format json --out /tmp/post.json
```

## 離線檢查環境與 Profile 權限狀態

```bash
xdog status --format json
```
