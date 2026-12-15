# xdog 執行任務清單

> 僅追蹤未完成待辦；完成項目移除並更新對應正式文件，歷史由 Git 追溯。

## 當前階段：P1（Phase 1 核心模組 BDD／TDD 實作與 CI／Release）

- [x] 初始化 `Cargo.toml`（僅 4 直接依賴：`clap`、`libc`、`serde`、`serde_json`）並鎖定 `Cargo.lock`
- [x] TDD 實作 `src/tools/atomic_file.rs` 與 `src/tools/file_lock.rs`
- [x] TDD 實作 `src/cdp/mod.rs`（含高頻 `Network.*` 優先保留佇列與 `poll_events`）
- [x] TDD 實作 `src/chrome/mod.rs`（官方 Chrome 偵測、`0700` Profile 隔離、無頭 Linux 臨時登入輔助）
- [x] TDD 實作 `src/x/mod.rs`（URL 白名單、獨立 `RequestLedger`、GraphQL 攔截、X Articles DOM＋GraphQL 混合與 ID 對齊、雙向作者 Thread、Quote `depth=1`、完整度帳本與防鎖號 fail-fast）
- [x] TDD 實作 `src/cli/mod.rs`、`src/lib.rs`、`src/main.rs` 與離線整合測試 `tests/e2e_offline.rs`
- [x] 建立 GitHub Actions `.github/workflows/ci.yml` 與 `.github/workflows/release.yml`（macOS ARM64 ＋ Linux ARM64 測試與自動打包）

## 後續階段

### P2：Coverage Gate 與 SHA-256 索引核對
- [ ] 建立 `config/coverage.toml`、`src/bin/coverage-run.rs`、`src/bin/coverage-gate.rs` 及對應 SDD
- [ ] 執行 `coverage-run` ＋ `coverage-gate` 確認 `src/` 自研正式檔逐檔 Line coverage ≥ 90%
- [x] 同步更新 `specs/index.md` 全部正式檔 SHA-256 雜湊

### P3：macOS 本機真實 Chrome 顯式驗收（須使用者明示授權）
- [ ] 撰寫 `tests/e2e_real_chrome.rs`（全部標示 `#[ignore]`）
- [ ] 以真實 5 類 X.com 網址（一般推文、Note Tweet、X Articles、Quote、Thread）進行顯式實測與完整性核對

### P4：無頭 Linux ARM64 伺服器實機驗收（須使用者明示授權）
- [ ] 驗證官方 Linux ARM64 Chrome `.deb` 安裝、次要帳號臨時 `xvfb+noVNC` 登入與端到端抓取

### Phase 2（後續獨立規格）
- [ ] 撰寫 `bookmarks`（含原生資料夾）與 `likes` 匯出網址清單規格並串接 `xdog fetch`
