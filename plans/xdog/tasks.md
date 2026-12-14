# xdog 執行任務清單

> 僅追蹤未完成待辦；完成項目移除並更新對應正式文件，歷史由 Git 追溯。

## 當前階段：P0（SDD 骨架與 Phase 1 核心規格）

- [x] 建立 `xdog` 基礎文件（`README.md`、`AGENTS.md`、`standards/`、`dependencies/`）
- [x] 建立 `plans/xdog/`（`plan.md`、`architecture.md`、`tasks.md`）
- [x] 建立 Phase 1 核心模組規格（`specs/cdp/`、`specs/chrome/`、`specs/x/`、`specs/cli/`、`specs/tools/`、`specs/index.md`）
- [ ] **待使用者審核定案 P0 規格**（核准後才進入 P1 建立 `Cargo.toml` 與開發程式）

## 後續階段（待 P0 核准後依序執行）

### P1：Phase 1 核心模組 BDD／TDD 實作（由 `@24` 專責 `q2-dev` Codex 執行）
- [ ] 建立 `Cargo.toml`（限 4 直接依賴：`clap`、`libc`、`serde`、`serde_json`）並鎖定 `Cargo.lock`
- [ ] TDD 實作 `src/tools/atomic_file.rs` 與 `src/tools/file_lock.rs`
- [ ] TDD 實作 `src/cdp/mod.rs`（含高頻 `Network` 事件緩衝與 deadline 控制）
- [ ] TDD 實作 `src/chrome/mod.rs`（官方 Chrome 偵測、`0700` Profile 隔離、Linux 臨時登入輔助）
- [ ] TDD 實作 `src/x/mod.rs`（URL 驗證、GraphQL Network 攔截解析、DOM 風控偵測、`completeness` 判定、5 條防鎖號硬規則）
- [ ] TDD 實作 `src/cli/mod.rs`、`src/lib.rs`、`src/main.rs` 與離線整合測試 `tests/e2e_offline.rs`

### P2：Coverage Gate 與 SHA-256 索引核對
- [ ] 建立 `config/coverage.toml`、`src/bin/coverage-run.rs`、`src/bin/coverage-gate.rs` 及對應 SDD
- [ ] 執行 `coverage-run` ＋ `coverage-gate` 確認 `src/` 自研正式檔逐檔 Line coverage ≥ 90%
- [ ] 同步更新 `specs/index.md` 全部正式檔 SHA-256 雜湊

### P3：macOS 本機住宅 IP 真實 Chrome 顯式驗收（須使用者明示授權）
- [ ] 撰寫 `tests/e2e_real_chrome.rs`（全部標示 `#[ignore]`）
- [ ] 以真實 5 類 X.com 網址（一般推文、Note Tweet、X Articles、Quote、Thread）進行顯式實測與完整性核對

### P4：OCI Linux ARM64 實機驗收與發布（須使用者明示授權）
- [ ] 驗證 OCI Ubuntu ARM64 官方 Google Chrome `.deb` 安裝與受控執行
- [ ] 視使用者指示建立 GitHub repo 與跨平台 CI／Releases workflow

### Phase 2（後續獨立規格）
- [ ] 撰寫 `bookmarks`（含原生資料夾）與 `likes` 抓取規格並串接 `xdog fetch`
