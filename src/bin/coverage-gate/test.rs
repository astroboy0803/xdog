use super::{
    evaluate, findings, has_executable_declaration, run_gate, rust_sources, Config, Finding,
};
use serde_json::json;
use std::{
    fs,
    time::{SystemTime, UNIX_EPOCH},
};

#[test]
fn parses_configuration_and_enforces_threshold_bounds() {
    let good =
        Config::parse("source_root = \"src\"\nline_threshold = 90.0\nreport = \"coverage.json\"")
            .unwrap();
    assert_eq!(good.threshold, 90.0);
    assert_eq!(good.source_root, "src");
    assert!(Config::parse("line_threshold = 90\nreport = \"r\"").is_err());
    assert!(Config::parse("source_root = \"src\"\nline_threshold = 101\nreport = \"r\"").is_err());
}

#[test]
fn enumerates_formal_rust_sources_and_fails_missing_or_low_coverage() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("xdog-gate-test-{nonce}"));
    fs::create_dir_all(root.join("nested")).unwrap();
    fs::write(root.join("nested/module.rs"), "fn covered() {}\n").unwrap();
    fs::write(root.join("nested/test.rs"), "fn test_only() {}\n").unwrap();
    let report = json!({"data":[{"files":[{"filename":"/workspace/src/nested/module.rs","summary":{"lines":{"count":10,"covered":9}}}]}]});
    let values = findings(&root, &report).unwrap();
    assert_eq!(values.len(), 1);
    assert_eq!(values[0].covered, 9);
    assert!(!evaluate(&values, 90.1));
    assert!(findings(&root, &json!({"data":[{"files":[]}]})).is_err());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn accepts_each_file_at_threshold_without_averaging() {
    let files = vec![
        Finding {
            path: "a.rs".into(),
            covered: 90,
            total: 100,
            percent: 90.0,
        },
        Finding {
            path: "b.rs".into(),
            covered: 89,
            total: 100,
            percent: 89.0,
        },
    ];
    assert!(!evaluate(&files, 90.0));
    assert!(evaluate(&files[..1], 90.0));
    assert!(!evaluate(&[], 90.0));
}

#[test]
fn source_inventory_excludes_only_test_files_and_recognizes_module_only_files() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("xdog-gate-inventory-{nonce}"));
    fs::create_dir_all(root.join("nested")).unwrap();
    fs::write(root.join("lib.rs"), "pub mod nested;\n// docs\n").unwrap();
    fs::write(root.join("nested/test.rs"), "#[test] fn test_only() {}\n").unwrap();
    fs::write(root.join("nested/code.rs"), "pub fn action() {}\n").unwrap();
    let sources = rust_sources(&root).unwrap();
    assert_eq!(sources.len(), 2);
    assert!(has_executable_declaration(&root.join("lib.rs")).unwrap());
    assert!(!has_executable_declaration(&root.join("nested/code.rs")).unwrap());
    assert!(!has_executable_declaration(&root.join("absent.rs"))
        .unwrap_err()
        .is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn malformed_report_shapes_and_zero_line_entries_are_handled_explicitly() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("xdog-gate-zero-{nonce}"));
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("module.rs"), "pub mod inner;\n").unwrap();
    let values = findings(&root, &json!({"data":[{"files":[]}]})).unwrap();
    assert_eq!(values[0].total, 0);
    assert_eq!(values[0].percent, 100.0);
    assert!(findings(&root, &json!({})).is_err());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn gate_reads_synthetic_reports_and_returns_results_or_threshold_failure() {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("xdog-gate-run-{nonce}"));
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("src/module.rs"), "pub mod child;\n").unwrap();
    fs::write(root.join("src/logic.rs"), "pub fn work() {}\n").unwrap();
    fs::write(
        root.join("report.json"),
        json!({"data":[{"files":[{"filename":"/synthetic/src/logic.rs","summary":{"lines":{"count":10,"covered":9}}}]}]}).to_string(),
    )
    .unwrap();
    fs::write(
        root.join("pass.toml"),
        "source_root = \"src\"\nline_threshold = 90\nreport = \"report.json\"\n",
    )
    .unwrap();
    fs::write(
        root.join("fail.toml"),
        "source_root = \"src\"\nline_threshold = 91\nreport = \"report.json\"\n",
    )
    .unwrap();
    let (threshold, measured) = run_gate(&root, "pass.toml").unwrap();
    assert_eq!(measured.len(), 2);
    assert!(evaluate(&measured, threshold));
    let (threshold, measured) = run_gate(&root, "fail.toml").unwrap();
    assert!(!evaluate(&measured, threshold));
    assert!(run_gate(&root, "missing.toml").is_err());
    fs::write(root.join("bad.json"), "invalid").unwrap();
    fs::write(
        root.join("bad.toml"),
        "source_root = \"src\"\nline_threshold = 0\nreport = \"bad.json\"\n",
    )
    .unwrap();
    assert!(run_gate(&root, "bad.toml")
        .unwrap_err()
        .contains("invalid coverage report"));
    fs::remove_dir_all(root).unwrap();
}
