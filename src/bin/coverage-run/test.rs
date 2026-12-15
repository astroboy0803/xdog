use super::{
    artifacts, collect_profiles, execute, filter_report, parse_string, parse_string_array, run,
    run_probes, run_tests, tool, Config,
};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::Path,
    process::Command,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

static ENV_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn parses_coverage_settings_and_arrays() {
    let config = Config::parse(
        "source_root = \"src\"\ninclude = [\"src/**/*.rs\"]\nexclude = [\"src/**/test.rs\", \"tests/**\"]\nline_threshold = 90.0\nreport = \"target/coverage/report.json\"\n",
    )
    .unwrap();
    assert_eq!(config.source_root, "src");
    assert_eq!(config.threshold, 90.0);
    assert_eq!(config.report, "target/coverage/report.json");
    assert_eq!(parse_string_array("[\"a\", \"b\"]").unwrap(), ["a", "b"]);
    assert!(parse_string_array("a").is_err());
}

#[test]
fn rejects_bad_settings_and_values() {
    assert!(parse_string("src").is_err());
    assert!(
        Config::parse("source_root = \"src\"\nline_threshold = 101\nreport = \"r\"\n").is_err()
    );
    assert!(Config::parse("not a setting").is_err());
    assert!(
        Config::parse("source_root = \"src\"\nline_threshold = 90\nreport = \"r\"\nextra = 1")
            .is_err()
    );
}

#[test]
fn extracts_only_cargo_executable_artifacts() {
    let data = br#"{"reason":"compiler-artifact","profile":{"test":true},"executable":"target/a"}
{"reason":"build-script-executed"}
not-json"#;
    assert_eq!(artifacts(data, true).unwrap().len(), 1);
    assert_eq!(
        artifacts(data, true).unwrap()[0],
        std::path::PathBuf::from("target/a")
    );
    assert_eq!(artifacts(data, false).unwrap().len(), 1);
}

fn temp_dir() -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!(
        "xdog-coverage-run-test-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

fn executable(path: &Path, content: &str) {
    fs::write(path, content).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn command_runner_reports_success_and_failure_output() {
    let success = run(&mut Command::new("/usr/bin/true")).unwrap();
    assert!(success.status.success());
    let failure = run(Command::new("/bin/sh").args(["-c", "echo controlled-error >&2; exit 7"]))
        .unwrap_err()
        .to_string();
    assert!(failure.contains("controlled-error"));
}

#[test]
fn report_filter_keeps_only_project_sources_and_rewrites_paths() {
    let root = temp_dir();
    let report = serde_json::json!({"data":[{"files":[
        {"filename":root.join("src/lib.rs").to_string_lossy(),"summary":{"lines":{"count":1,"covered":1}}},
        {"filename":root.join("src/module/test.rs").to_string_lossy(),"summary":{"lines":{"count":1,"covered":1}}},
        {"filename":root.join("tests/e2e.rs").to_string_lossy(),"summary":{"lines":{"count":1,"covered":1}}},
        {"filename":"/dependency/src/lib.rs","summary":{"lines":{"count":1,"covered":1}}}
    ]}]});
    let bytes = filter_report(report.to_string().as_bytes(), &root).unwrap();
    assert!(!String::from_utf8_lossy(&bytes).contains(&root.to_string_lossy().to_string()));
    let filtered: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let files = filtered["data"][0]["files"].as_array().unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0]["filename"], "src/lib.rs");
    fs::remove_dir_all(root).unwrap();
    assert!(filter_report(b"{}", Path::new(".")).is_err());
}

#[test]
fn empty_profile_sets_and_missing_matching_tool_are_reported() {
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let root = temp_dir();
    assert!(collect_profiles(&root)
        .unwrap_err()
        .to_string()
        .contains("no profile data"));
    fs::write(root.join("one.profraw"), b"sample").unwrap();
    assert_eq!(collect_profiles(&root).unwrap().len(), 1);
    fs::write(root.join("notes.txt"), b"ignored").unwrap();
    assert_eq!(collect_profiles(&root).unwrap().len(), 1);
    fs::remove_dir_all(root).unwrap();

    assert!(tool("tool-that-is-not-installed")
        .unwrap_err()
        .to_string()
        .contains("matching the Rust compiler LLVM version"));
}

#[test]
fn test_and_probe_process_selection_runs_known_binaries_and_skips_unknown_ones() {
    let root = temp_dir();
    let test = root.join("test-bin");
    let xdog = root.join("xdog");
    let coverage = root.join("coverage-run");
    let unknown = root.join("other-tool");
    executable(&test, "#!/bin/sh\nexit 0\n");
    executable(
        &xdog,
        "#!/bin/sh\ncase \"$1\" in\n--help) exit 0 ;;\nfetch) echo 'coverage probe body' ;;\nesac\n",
    );
    for path in [&coverage, &unknown] {
        executable(path, "#!/bin/sh\nexit 0\n");
    }
    run_tests(std::slice::from_ref(&test), &root).unwrap();
    run_probes(&[xdog, coverage, unknown], &root).unwrap();
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn orchestrates_instrumented_offline_commands_and_removes_profiles() {
    let _guard = ENV_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let root = temp_dir();
    let fake_test = root.join("fake-test");
    let fake_run = root.join("coverage-run");
    let fake_gate = root.join("coverage-gate");
    let fake_cargo = root.join("fake-cargo");
    let fake_profdata = root.join("llvm-profdata");
    let fake_cov = root.join("llvm-cov");
    let profile_writer = "#!/bin/sh\nprintf '%s' coverage > \"$LLVM_PROFILE_FILE\"\n";
    executable(&fake_test, profile_writer);
    executable(&fake_run, profile_writer);
    executable(&fake_gate, profile_writer);
    executable(&fake_cargo, &format!("#!/bin/sh\ncase \"$1\" in\ntest) echo '{{\"reason\":\"compiler-artifact\",\"profile\":{{\"test\":true}},\"executable\":\"{}\"}}' ;;\nbuild) echo '{{\"reason\":\"compiler-artifact\",\"profile\":{{\"test\":false}},\"executable\":\"{}\"}}'; echo '{{\"reason\":\"compiler-artifact\",\"profile\":{{\"test\":false}},\"executable\":\"{}\"}}' ;;\nesac\n", fake_test.display(), fake_run.display(), fake_gate.display()));
    executable(&fake_profdata, "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo 'Homebrew LLVM version 23.1.7'; exit 0; fi\nwhile [ $# -gt 0 ]; do if [ \"$1\" = \"-o\" ]; then shift; : > \"$1\"; fi; shift; done\n");
    executable(&fake_cov, "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo 'Homebrew LLVM version 23.1.7'; exit 0; fi\nprintf '{\"data\":[{\"files\":[]}]}'\n");
    // Match the available compiler version for tool discovery.
    let rustc = Command::new("rustc")
        .args(["--version", "--verbose"])
        .output()
        .unwrap();
    let version = String::from_utf8_lossy(&rustc.stdout)
        .lines()
        .find_map(|line| line.strip_prefix("LLVM version: "))
        .unwrap()
        .to_owned();
    executable(&fake_profdata, &format!("#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo 'Homebrew LLVM version {version}'; exit 0; fi\nwhile [ $# -gt 0 ]; do if [ \"$1\" = \"-o\" ]; then shift; : > \"$1\"; fi; shift; done\n"));
    executable(&fake_cov, &format!("#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo 'Homebrew LLVM version {version}'; exit 0; fi\nprintf '{{\"data\":[{{\"files\":[]}}]}}'\n"));

    let keys = ["CARGO", "LLVM_PROFDATA", "LLVM_COV"];
    let previous: Vec<_> = keys
        .iter()
        .map(|key| (*key, std::env::var_os(key)))
        .collect();
    std::env::set_var("CARGO", &fake_cargo);
    std::env::set_var("LLVM_PROFDATA", &fake_profdata);
    std::env::set_var("LLVM_COV", &fake_cov);
    fs::write(root.join("config.toml"), "source_root = \"src\"\nline_threshold = 90\nreport = \"target/coverage/test-report.json\"\n").unwrap();
    let report_path = "target/coverage/test-report.json";
    let result = execute(&root, "config.toml");
    for (key, value) in previous {
        if let Some(value) = value {
            std::env::set_var(key, value)
        } else {
            std::env::remove_var(key)
        }
    }
    result.unwrap();
    assert!(root.join(report_path).is_file());
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join(report_path)).unwrap()).unwrap();
    assert_eq!(report["data"][0]["files"].as_array().unwrap().len(), 0);
    assert!(fs::read_dir(std::env::temp_dir())
        .unwrap()
        .filter_map(Result::ok)
        .all(|entry| !entry
            .file_name()
            .to_string_lossy()
            .starts_with(&format!("xdog-coverage-{}-", std::process::id()))));
    fs::remove_dir_all(root).unwrap();
}
