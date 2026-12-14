# file_lock 規格

## 摘要

提供基於 POSIX `flock` 的跨行程獨佔檔案鎖（`FileLock` RAII guard），確保同一隔離 Chrome Profile 在任何時刻僅由單一 `xdog` 行程存取（落實 `X-SAFE-02` 防鎖號規則）。

## 職責與邊界

本目標負責：
- 以非阻塞 `LOCK_EX | LOCK_NB` 取得指定鎖檔的獨佔鎖。
- 若鎖已被另一行程持有，立即回傳 `LockError::Busy`（不無限死等）。
- `Drop` 時自動釋放鎖並關閉檔案描述符。

## 公開介面

| 名稱 | 類型 | 用途 | 對應規格 |
|---|---|---|---|
| `FileLock` | 結構 | 持有獨佔鎖之 RAII 守衛 | `FL-01` |
| `FileLock::try_acquire(path)` | 函式 | 非阻塞嘗試取得獨佔鎖 | `FL-01` |

## 行為規格

### FL-01：非阻塞獨佔鎖與自動釋放
- 鎖檔不存在時建立（權限 `0600`）並以 `libc::flock(fd, LOCK_EX | LOCK_NB)` 鎖定。
- 第二次對同一鎖檔呼叫 `try_acquire` 回傳 `LockError::Busy`。
- 原 `FileLock` 離開 scope（`Drop`）後，後續呼叫可再次成功取得鎖。

## 實作設計

- 程式位置：`src/tools/file_lock.rs`（單元測試位於 `src/tools/file_lock/test.rs`）。
