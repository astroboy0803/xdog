# x 使用範例

> 範例僅供理解模組呼叫方式與輸出形狀，正式契約以 [spec.md](spec.md) 為準。

## 驗證並標準化網址

```rust
let target = xdog::x::normalize_url("https://twitter.com/example/status/1234567890?s=20")?;
assert_eq!(target.canonical_url, "https://x.com/example/status/1234567890");
```

## 抓取完整內容（含完整度檢查）

```rust
let opts = xdog::x::FetchOptions::default(); // max_scrolls = 5
let doc = xdog::x::fetch_url(&mut cdp_client, &target, &opts)?;
println!("completeness={:?}, missing={:?}", doc.completeness, doc.missing_reasons);
```

## 輸出 JSON 結構示意（Partial 情境）

```json
{
  "source_url": "https://x.com/example/status/1234567890",
  "canonical_url": "https://x.com/example/status/1234567890",
  "captured_at": "2026-12-14T10:00:00Z",
  "completeness": "partial",
  "aspect_status": {
    "text": "full",
    "note_tweet": "not_applicable",
    "article": "not_applicable",
    "quote": "tombstone",
    "thread": "full",
    "media": "full"
  },
  "missing_reasons": [
    "quoted tweet unavailable (protected or deleted)"
  ]
}
```
