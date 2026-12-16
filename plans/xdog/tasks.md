# xdog 執行任務清單

> 僅追蹤未完成待辦；完成項目移除並更新對應正式文件，歷史由 Git 追溯。

## 當前階段：P4（無頭 Linux ARM64 伺服器實機驗收；準備發布 `v0.1.0`）

### P3 剩餘可選項目
- [ ] 補齊 `tests/e2e_real_chrome.rs`（全部標示 `#[ignore]`，供本機手動重現真實瀏覽器整合測試）

### P4：無頭 Linux ARM64 伺服器實機驗收（須使用者明示授權）
- [ ] 驗證官方 Linux ARM64 Chrome `.deb` 安裝、次要帳號臨時 `xvfb+noVNC` 登入與 `--xvfb` 端到端抓取

### Phase 2（後續獨立規格）
- [ ] 撰寫 `bookmarks`（含原生資料夾）與 `likes` 匯出網址清單規格並串接 `xdog fetch`
