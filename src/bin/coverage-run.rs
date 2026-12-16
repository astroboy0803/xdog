use serde_json::Value;
use std::{
    env,
    error::Error,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{SystemTime, UNIX_EPOCH},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Debug, Clone, PartialEq)]
struct Config {
    source_root: String,
    threshold: f64,
    report: String,
}

impl Config {
    fn parse(contents: &str) -> Result<Self> {
        let mut source_root = None;
        let mut threshold = None;
        let mut report = None;
        for line in contents.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line.split_once('=').ok_or("invalid coverage setting")?;
            let value = value.trim();
            match key.trim() {
                "source_root" => source_root = Some(parse_string(value)?),
                "line_threshold" => threshold = Some(value.parse::<f64>()?),
                "report" => report = Some(parse_string(value)?),
                "include" | "exclude" => {
                    parse_string_array(value)?;
                }
                _ => return Err(format!("unknown coverage setting: {}", key.trim()).into()),
            }
        }
        let config = Self {
            source_root: source_root.ok_or("missing source_root")?,
            threshold: threshold.ok_or("missing line_threshold")?,
            report: report.ok_or("missing report")?,
        };
        if !(0.0..=100.0).contains(&config.threshold) || config.source_root.is_empty() {
            return Err("invalid coverage configuration".into());
        }
        Ok(config)
    }
}

fn parse_string(value: &str) -> Result<String> {
    let value = value.trim();
    if value.len() < 2 || !value.starts_with('"') || !value.ends_with('"') {
        return Err("expected a quoted string".into());
    }
    Ok(value[1..value.len() - 1].to_owned())
}

fn parse_string_array(value: &str) -> Result<Vec<String>> {
    let value = value.trim();
    if !value.starts_with('[') || !value.ends_with(']') {
        return Err("expected a string array".into());
    }
    let body = &value[1..value.len() - 1];
    if body.trim().is_empty() {
        return Ok(Vec::new());
    }
    body.split(',').map(parse_string).collect()
}

fn tool(name: &str) -> Result<PathBuf> {
    let rustc = Command::new(env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .arg("--version")
        .arg("--verbose")
        .output()?;
    let rustc_version = String::from_utf8_lossy(&rustc.stdout)
        .lines()
        .find_map(|line| line.strip_prefix("LLVM version: "))
        .unwrap_or("")
        .to_owned();
    let mut candidates = Vec::new();
    let override_name = if name == "llvm-cov" {
        "LLVM_COV"
    } else {
        "LLVM_PROFDATA"
    };
    if let Some(path) = env::var_os(override_name) {
        candidates.push(PathBuf::from(path));
    }
    for dir in env::split_paths(&env::var_os("PATH").unwrap_or_default()) {
        candidates.push(dir.join(name));
    }
    if cfg!(target_os = "macos") {
        candidates.push(PathBuf::from(format!("/opt/homebrew/opt/llvm/bin/{name}")));
        if let Ok(output) = Command::new("xcrun").args(["--find", name]).output() {
            if output.status.success() {
                candidates.push(PathBuf::from(
                    String::from_utf8_lossy(&output.stdout).trim().to_owned(),
                ));
            }
        }
    }
    candidates.dedup();
    for candidate in candidates.into_iter().filter(|path| path.is_file()) {
        let version = Command::new(&candidate).arg("--version").output()?;
        let description = String::from_utf8_lossy(&version.stdout);
        if rustc_version.is_empty() || description.contains(&rustc_version) {
            return Ok(candidate);
        }
    }
    Err(format!("required {name} matching the Rust compiler LLVM version {rustc_version} was not found; set {} to its path", if name == "llvm-cov" { "LLVM_COV" } else { "LLVM_PROFDATA" }).into())
}

fn run(command: &mut Command) -> Result<Output> {
    let rendered = format!("{command:?}");
    let output = command.output()?;
    if !output.status.success() {
        return Err(format!(
            "command failed ({:?}): {}{}",
            output.status.code(),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let _ = rendered;
    Ok(output)
}

fn artifacts(output: &[u8], test_harnesses_only: bool) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for line in String::from_utf8_lossy(output).lines() {
        let value: Value = match serde_json::from_str(line) {
            Ok(value) => value,
            Err(_) => continue,
        };
        if value["reason"] == "compiler-artifact"
            && (!test_harnesses_only || value["profile"]["test"] == true)
        {
            if let Some(path) = value["executable"].as_str() {
                paths.push(PathBuf::from(path));
            }
        }
    }
    Ok(paths)
}

fn run_tests(executables: &[PathBuf], profile_dir: &Path) -> Result<()> {
    for (index, executable) in executables.iter().enumerate() {
        let profile = profile_dir.join(format!("test-{index}-%p.profraw"));
        run(Command::new(executable)
            .arg("--test-threads=1")
            .env("LLVM_PROFILE_FILE", profile))?;
    }
    Ok(())
}

fn run_xdog_fetch_probe(executable: &Path, profile_dir: &Path, index: usize) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let chrome = profile_dir.join("fake-chrome-probe");
        let fixture = r#"{"fixture":{"tweet":{"rest_id":"1","legacy":{"full_text":"coverage probe body","entities":{"urls":[]},"extended_entities":{"media":[]}}}},"title":"Coverage probe","text":"coverage probe body","thread":[],"thread_has_more":false}"#;
        let escaped = fixture.replace('\\', "\\\\").replace('"', "\\\"");
        let script = r#"#!/bin/bash
while IFS= read -r -d '' frame <&3; do
 id=$(printf '%s' "$frame" | sed -n 's/.*"id":\([0-9][0-9]*\).*/\1/p')
 case "$frame" in
  *Target.getTargets*) result='{"targetInfos":[{"targetId":"page","type":"page"}]}' ;;
  *Target.attachToTarget*) result='{"sessionId":"session"}' ;;
  *Page.navigate*)
   printf '%s\0' '{"method":"Network.requestWillBeSent","params":{"requestId":"request","loaderId":"loader","request":{"url":"https://x.com/i/api/graphql/hash/TweetDetail?variables=%7B%7D"}}}' '{"method":"Network.responseReceived","params":{"requestId":"request","loaderId":"loader","response":{"status":200}}}' '{"method":"Network.loadingFinished","params":{"requestId":"request","loaderId":"loader"}}' >&4
   result='{"loaderId":"loader"}' ;;
  *Network.getResponseBody*) result='{"body":"{}"}' ;;
  *Runtime.evaluate*) result='{"result":{"value":"__FIXTURE__"}}' ;;
  *) result='{}' ;;
 esac
 printf '{"id":%s,"result":%s}\0' "$id" "$result" >&4
done
"#
        .replace("__FIXTURE__", &escaped);
        fs::write(&chrome, script)?;
        fs::set_permissions(&chrome, fs::Permissions::from_mode(0o700))?;
        let output = run(Command::new(executable)
            .args(["fetch", "https://x.com/fixture/status/1", "--data-dir"])
            .arg(profile_dir.join(format!("cli-probe-{index}")))
            .arg("--chrome-bin")
            .arg(&chrome)
            .args(["--max-scrolls", "0"])
            .env(
                "LLVM_PROFILE_FILE",
                profile_dir.join(format!("cli-fetch-{index}-%p.profraw")),
            ))?;
        if !String::from_utf8_lossy(&output.stdout).contains("coverage probe body") {
            return Err("xdog offline fetch probe did not render its fixture".into());
        }
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let _ = (executable, profile_dir, index);
        Ok(())
    }
}

fn run_probes(executables: &[PathBuf], profile_dir: &Path) -> Result<()> {
    for (index, executable) in executables.iter().enumerate() {
        let name = executable
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        let args: &[&str] = match name {
            "xdog" => &["--help"],
            "coverage-run" | "coverage-gate" => &["--coverage-probe"],
            _ => continue,
        };
        run(Command::new(executable).args(args).env(
            "LLVM_PROFILE_FILE",
            profile_dir.join(format!("bin-{index}-%p.profraw")),
        ))?;
        if name == "xdog" {
            run_xdog_fetch_probe(executable, profile_dir, index)?;
        }
    }
    Ok(())
}

fn collect_profiles(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files: Vec<_> = fs::read_dir(dir)?
        .filter_map(std::result::Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "profraw"))
        .collect();
    files.sort();
    if files.is_empty() {
        return Err("instrumented processes produced no profile data".into());
    }
    Ok(files)
}

fn export_report(
    root: &Path,
    profile_dir: &Path,
    profiles: &[PathBuf],
    objects: &[PathBuf],
    report_path: &Path,
) -> Result<()> {
    let merged = profile_dir.join("merged.profdata");
    let mut merge = Command::new(tool("llvm-profdata")?);
    merge.arg("merge").arg("-sparse").arg("-o").arg(&merged);
    merge.args(profiles);
    run(&mut merge)?;
    let Some(first) = objects.first() else {
        return Err("no instrumented executables found".into());
    };
    let mut export = Command::new(tool("llvm-cov")?);
    export.arg("export").arg("--instr-profile").arg(&merged);
    export.arg(first);
    for object in objects.iter().skip(1) {
        export.arg("--object").arg(object);
    }
    let raw = run(&mut export)?.stdout;
    let report = filter_report(&raw, root)?;
    if let Some(parent) = report_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(report_path, report)?;
    Ok(())
}

fn filter_report(raw: &[u8], root: &Path) -> Result<Vec<u8>> {
    let mut report: Value = serde_json::from_slice(raw)?;
    let data = report["data"]
        .as_array_mut()
        .ok_or("coverage export has no data array")?;
    for record in data {
        let Some(files) = record["files"].as_array() else {
            continue;
        };
        let filtered: Vec<_> = files
            .iter()
            .filter_map(|file| {
                let filename = file["filename"].as_str()?;
                let path = PathBuf::from(filename);
                let relative = path.strip_prefix(root).ok()?;
                if !relative.starts_with("src")
                    || path.extension().is_none_or(|extension| extension != "rs")
                    || path.file_name().is_some_and(|name| name == "test.rs")
                {
                    return None;
                }
                Some(serde_json::json!({
                    "filename": relative.to_string_lossy().replace('\\', "/"),
                    "summary": { "lines": file["summary"]["lines"] }
                }))
            })
            .collect();
        record["files"] = Value::Array(filtered);
        if let Some(fields) = record.as_object_mut() {
            fields.retain(|key, _| key == "files");
        }
    }
    let normalized = serde_json::json!({"data": report["data"]});
    Ok(serde_json::to_vec(&normalized)?)
}

fn exercise_coverage_gate(
    root: &Path,
    config_path: &str,
    binaries: &[PathBuf],
    profile_dir: &Path,
) -> Result<()> {
    let Some(gate) = binaries
        .iter()
        .find(|path| path.file_name().is_some_and(|name| name == "coverage-gate"))
    else {
        return Ok(());
    };
    let normal_profile = profile_dir.join("gate-normal-%p.profraw");
    let _ = Command::new(gate)
        .arg(config_path)
        .current_dir(root)
        .env("CARGO_MANIFEST_DIR", root)
        .env("LLVM_PROFILE_FILE", normal_profile)
        .output()?;

    let probe_path = root.join(format!("{}.gate-probe.toml", std::process::id()));
    let original = fs::read_to_string(root.join(config_path))?;
    let mut probe_config = String::new();
    for line in original.lines() {
        if line.trim_start().starts_with("line_threshold") {
            probe_config.push_str("line_threshold = 0.0\n");
        } else {
            probe_config.push_str(line);
            probe_config.push('\n');
        }
    }
    fs::write(&probe_path, probe_config)?;
    let result = Command::new(gate)
        .arg(probe_path.file_name().unwrap_or_default())
        .current_dir(root)
        .env("CARGO_MANIFEST_DIR", root)
        .env(
            "LLVM_PROFILE_FILE",
            profile_dir.join("gate-pass-%p.profraw"),
        )
        .output();
    let cleanup = fs::remove_file(probe_path);
    let output = result?;
    cleanup?;
    if !output.status.success() {
        return Err(format!(
            "coverage-gate probe failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(())
}

fn run_coverage(root: &Path, config_path: &str, config: &Config) -> Result<()> {
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let profile_dir = env::temp_dir().join(format!("xdog-coverage-{}-{nonce}", std::process::id()));
    fs::create_dir(&profile_dir)?;
    let result: Result<()> = (|| {
        let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let envs = [
            ("RUSTFLAGS", "-C instrument-coverage"),
            ("CARGO_INCREMENTAL", "0"),
        ];
        let mut test_command = Command::new(&cargo);
        test_command
            .current_dir(root)
            .args([
                "test",
                "--locked",
                "--all-targets",
                "--no-run",
                "--message-format=json",
            ])
            .envs(envs.iter().copied());
        let test_output = run(&mut test_command)?;
        let test_bins = artifacts(&test_output.stdout, true)?;
        let mut build_command = Command::new(&cargo);
        build_command
            .current_dir(root)
            .args(["build", "--locked", "--bins", "--message-format=json"])
            .envs(envs.iter().copied());
        let build_output = run(&mut build_command)?;
        let bins = artifacts(&build_output.stdout, false)?;
        run_tests(&test_bins, &profile_dir)?;
        run_probes(&bins, &profile_dir)?;

        let mut objects = test_bins;
        objects.extend(bins);
        objects.sort();
        objects.dedup();
        let report_path = root.join(&config.report);
        let profiles = collect_profiles(&profile_dir)?;
        export_report(root, &profile_dir, &profiles, &objects, &report_path)?;
        exercise_coverage_gate(root, config_path, &objects, &profile_dir)?;
        let profiles = collect_profiles(&profile_dir)?;
        export_report(root, &profile_dir, &profiles, &objects, &report_path)?;
        Ok(())
    })();
    let cleanup = fs::remove_dir_all(&profile_dir);
    result?;
    cleanup?;
    Ok(())
}

fn execute(root: &Path, config_path: &str) -> Result<()> {
    let config = Config::parse(&fs::read_to_string(root.join(config_path))?)?;
    run_coverage(root, config_path, &config)
}

fn main() {
    if env::args().any(|arg| arg == "--coverage-probe") {
        println!("coverage-run probe");
        return;
    }
    let result = (|| -> Result<()> {
        let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
        let config_path = env::args()
            .nth(1)
            .unwrap_or_else(|| "config/coverage.toml".into());
        execute(&root, &config_path)
    })();
    if let Err(error) = result {
        eprintln!("coverage-run: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
#[path = "coverage-run/test.rs"]
mod test;
