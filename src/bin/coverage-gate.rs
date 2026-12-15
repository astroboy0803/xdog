use serde_json::Value;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, PartialEq)]
struct Config {
    source_root: String,
    threshold: f64,
    report: String,
}

#[derive(Debug, Clone, PartialEq)]
struct Finding {
    path: String,
    covered: u64,
    total: u64,
    percent: f64,
}

fn quoted_setting(contents: &str, name: &str) -> Option<String> {
    contents.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        if key.trim() != name {
            return None;
        }
        let value = value.trim();
        (value.starts_with('"') && value.ends_with('"') && value.len() >= 2)
            .then(|| value[1..value.len() - 1].to_owned())
    })
}

impl Config {
    fn parse(contents: &str) -> Result<Self, String> {
        let source_root =
            quoted_setting(contents, "source_root").ok_or("missing or invalid source_root")?;
        let report = quoted_setting(contents, "report").ok_or("missing or invalid report")?;
        let threshold = contents
            .lines()
            .find_map(|line| {
                let (key, value) = line.split_once('=')?;
                (key.trim() == "line_threshold")
                    .then(|| value.trim().parse::<f64>().ok())
                    .flatten()
            })
            .ok_or("missing or invalid line_threshold")?;
        if !(0.0..=100.0).contains(&threshold) {
            return Err("line_threshold must be between 0 and 100".into());
        }
        Ok(Self {
            source_root,
            threshold,
            report,
        })
    }
}

fn rust_sources(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut sources = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in
            fs::read_dir(&dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?
        {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs")
                && path.file_name().is_some_and(|name| name != "test.rs")
            {
                sources.push(path);
            }
        }
    }
    sources.sort();
    Ok(sources)
}

fn source_key(path: &str) -> String {
    path.replace('\\', "/")
}

fn find_file<'a>(files: &'a [Value], source: &Path, root: &Path) -> Option<&'a Value> {
    let relative = source
        .strip_prefix(root)
        .ok()?
        .to_string_lossy()
        .replace('\\', "/");
    files.iter().find(|file| {
        file["filename"].as_str().is_some_and(|name| {
            let key = source_key(name);
            key == relative || key.ends_with(&format!("/{relative}"))
        })
    })
}

fn has_executable_declaration(path: &Path) -> Result<bool, String> {
    let content = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let statements: Vec<_> = content
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("//"))
        .collect();
    Ok(!statements.is_empty()
        && statements
            .iter()
            .all(|line| line.starts_with("pub mod ") && line.ends_with(';')))
}

fn findings(source_root: &Path, report: &Value) -> Result<Vec<Finding>, String> {
    let files = report["data"][0]["files"]
        .as_array()
        .ok_or("coverage report has no data.files array")?;
    rust_sources(source_root)?
        .into_iter()
        .map(|path| {
            if has_executable_declaration(&path)? {
                return Ok(Finding {
                    path: path.to_string_lossy().into_owned(),
                    covered: 0,
                    total: 0,
                    percent: 100.0,
                });
            }
            let Some(file) = find_file(files, &path, source_root) else {
                return Err(format!(
                    "{} is missing from coverage report",
                    path.display()
                ));
            };
            let lines = &file["summary"]["lines"];
            let total = lines["count"]
                .as_u64()
                .ok_or_else(|| format!("{} has no line count", path.display()))?;
            let covered = lines["covered"]
                .as_u64()
                .ok_or_else(|| format!("{} has no covered-line count", path.display()))?;
            let percent = if total == 0 {
                100.0
            } else {
                covered as f64 * 100.0 / total as f64
            };
            Ok(Finding {
                path: path.to_string_lossy().into_owned(),
                covered,
                total,
                percent,
            })
        })
        .collect()
}

fn evaluate(findings: &[Finding], threshold: f64) -> bool {
    !findings.is_empty() && findings.iter().all(|f| f.percent >= threshold)
}

fn run_gate(root: &Path, config_path: &str) -> Result<(f64, Vec<Finding>), String> {
    let config = Config::parse(
        &fs::read_to_string(root.join(config_path)).map_err(|error| error.to_string())?,
    )?;
    let data: Value = serde_json::from_slice(
        &fs::read(root.join(&config.report)).map_err(|error| error.to_string())?,
    )
    .map_err(|error| format!("invalid coverage report: {error}"))?;
    let measured = findings(&root.join(&config.source_root), &data)?;
    Ok((config.threshold, measured))
}

fn main() {
    if env::args().any(|arg| arg == "--coverage-probe") {
        println!("coverage-gate probe");
        return;
    }
    let result = (|| -> Result<(), String> {
        let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR").map_err(|e| e.to_string())?);
        let config_path = env::args()
            .nth(1)
            .unwrap_or_else(|| "config/coverage.toml".into());
        let (threshold, measured) = run_gate(&root, &config_path)?;
        for finding in &measured {
            println!(
                "{:.2}% ({}/{}) {}",
                finding.percent, finding.covered, finding.total, finding.path
            );
        }
        if evaluate(&measured, threshold) {
            Ok(())
        } else {
            Err(format!(
                "one or more source files are below {:.2}% line coverage",
                threshold
            ))
        }
    })();
    if let Err(error) = result {
        eprintln!("coverage-gate: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
#[path = "coverage-gate/test.rs"]
mod test;
