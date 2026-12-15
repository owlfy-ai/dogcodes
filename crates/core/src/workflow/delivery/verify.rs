use super::{Delivery, Path, Verification, git};
use agent_protocol::workflow::Check;
use sha2::{Digest, Sha256};
use std::{process::Stdio, time::Duration};

pub(super) fn detect(root: &Path) -> Vec<Check> {
    let exists = |file: &str| root.join(file).is_file();
    let mut checks = vec![];
    if exists("package.json") && exists("pnpm-lock.yaml") {
        checks.push(Check::PnpmCi);
    } else if exists("package.json") && exists("package-lock.json") {
        checks.push(Check::NpmCi);
    }
    if let Ok(json) = std::fs::read(root.join("package.json"))
        && let Ok(package) = serde_json::from_slice::<serde_json::Value>(&json)
        && let Some(test) = package["scripts"]["test"].as_str()
        && !test.trim().is_empty()
        && !test.contains("no test specified")
    {
        let manager = package["packageManager"].as_str().unwrap_or("");
        checks.push(
            if manager.starts_with("pnpm@") || exists("pnpm-lock.yaml") {
                Check::Pnpm
            } else if manager.starts_with("yarn@") || exists("yarn.lock") {
                Check::Yarn
            } else if manager.starts_with("bun@") || exists("bun.lock") {
                Check::Bun
            } else {
                Check::Npm
            },
        );
    } else if exists("package.json") {
        if exists("tsconfig.electron.json") && root.join("tests").is_dir() {
            checks.extend([Check::ElectronTsc, Check::NodeModules]);
        } else {
            checks.push(Check::Node);
        }
    }
    if exists("Cargo.toml") {
        checks.push(Check::Cargo);
    }
    if exists("go.mod") {
        checks.push(Check::Go);
    }
    if exists("pytest.ini") || exists("pyproject.toml") || exists("setup.py") {
        checks.push(Check::Pytest);
    } else if root.join("tests").is_dir() && checks.is_empty() {
        checks.push(Check::Unittest);
    }
    if checks.is_empty() {
        checks.push(Check::Missing);
    }
    checks
}

fn argv(check: Check) -> &'static [&'static str] {
    match check {
        Check::WebBuild => &["npm", "run", "build"],
        Check::NpmCi => &["npm", "ci", "--ignore-scripts", "--no-audit", "--no-fund"],
        Check::PnpmCi => &["pnpm", "install", "--frozen-lockfile", "--ignore-scripts"],
        Check::ElectronTsc => &[
            "node",
            "node_modules/typescript/bin/tsc",
            "-p",
            "tsconfig.electron.json",
        ],
        Check::NodeModules => &["node", "--test", "tests/*.test.mjs"],
        Check::Npm => &["npm", "test"],
        Check::Pnpm => &["pnpm", "test"],
        Check::Yarn => &["yarn", "test"],
        Check::Bun => &["bun", "test"],
        Check::Node => &["node", "--test"],
        Check::Cargo => &["cargo", "test", "--workspace", "--locked"],
        Check::Go => &["go", "test", "./..."],
        Check::GoVerbose => &["go", "test", "-v", "./..."],
        Check::Pytest => &["python3", "-m", "pytest"],
        Check::PytestVerbose => &["python3", "-m", "pytest", "-v"],
        Check::Unittest => &["python3", "-m", "unittest", "discover", "-s", "tests"],
        Check::UnittestVerbose => &["python3", "-m", "unittest", "discover", "-s", "tests", "-v"],
        Check::Missing | Check::Acceptance => &[],
    }
}

pub(super) fn environment() -> String {
    format!(
        "{}-{} CI=1 NO_COLOR=1",
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

pub(super) fn definition(check: Check, head: &str, env: &str) -> String {
    hex::encode(Sha256::digest(format!(
        "v1 {head} {env} {}",
        argv(check).join(" ")
    )))
}

pub(super) async fn execute(d: &Delivery, check: Check) -> Result<Verification, &'static str> {
    let args = argv(check);
    if args.is_empty() {
        return Err("missing_test_command");
    }
    let dir = git::candidate(d);
    git::checkout(d, &dir, &d.head).await?;
    let mut cmd = tokio::process::Command::new(args[0]);
    cmd.current_dir(&dir)
        .args(&args[1..])
        .env_clear()
        .env("CI", "1")
        .env("NO_COLOR", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for var in [
        "PATH",
        "HOME",
        "TMPDIR",
        "TMP",
        "TEMP",
        "SystemRoot",
        "USERPROFILE",
        "LANG",
        "CARGO_HOME",
        "RUSTUP_HOME",
        "PNPM_HOME",
    ] {
        if let Some(v) = std::env::var_os(var) {
            cmd.env(var, v);
        }
    }
    if let Some(path) = agent_runtime::current_path() {
        cmd.env("PATH", path);
    }
    let child = process_scope::OwnedChild::spawn_without_terminal(cmd)
        .map_err(|_| "test_runner_unavailable")?;
    let output = tokio::time::timeout(
        Duration::from_mins(15),
        child.quick_retirement().wait_with_output(4 * 1024 * 1024),
    )
    .await
    .map_err(|_| "test_timeout")?
    .map_err(|_| "test_interrupted")?;
    let exit = output.status.code().ok_or("test_interrupted")?;
    git::checkout(d, &dir, &d.head).await?;
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if exit == 0 && !has_evidence(check, &text) {
        return Err("missing_test_evidence");
    }
    let tail = text.chars().count().saturating_sub(6000);
    Ok(Verification {
        cases: super::acceptance::record_markers(&text),
        round: d.round,
        head: d.head.clone(),
        check,
        definition: definition(check, &d.head, &environment()),
        command: args.join(" "),
        environment: environment(),
        at: chrono::Utc::now().timestamp_millis(),
        exit: Some(exit),
        output: text.chars().skip(tail).collect(),
    })
}

// A successful build or a no-op package script is insufficient. For JS
// wrappers require a recognized positive test counter, never a prose claim.
fn has_evidence(check: Check, output: &str) -> bool {
    let positive = |n: &str| n.parse::<usize>().is_ok_and(|n| n > 0);
    let node = || {
        output.lines().any(|line| {
            line.strip_prefix("# pass ")
                .or_else(|| line.strip_prefix("ℹ pass "))
                .is_some_and(|n| positive(n.trim()))
        })
    };
    match check {
        Check::Missing | Check::Acceptance => false,
        Check::Node | Check::NodeModules => node(),
        Check::Npm | Check::Pnpm | Check::Yarn | Check::Bun => {
            node()
                || output.lines().any(|line| {
                    let line = line.trim();
                    let mut words = line.split_whitespace();
                    let first = words.next().unwrap_or("");
                    let second = words.next().unwrap_or("");
                    let count = if matches!(first, "Tests" | "Tests:") {
                        second
                    } else {
                        first
                    };
                    let unit = if count == first {
                        second
                    } else {
                        words.next().unwrap_or("")
                    };
                    positive(count)
                        && matches!(unit.trim_end_matches(','), "passed" | "passing" | "pass")
                })
        }
        Check::Cargo => output
            .lines()
            .any(|l| l.contains("test result: ok.") && !l.contains("ok. 0 passed")),
        Check::GoVerbose | Check::Go => output
            .lines()
            .any(|l| l.starts_with("ok\t") || l.starts_with("ok  ")),
        Check::UnittestVerbose | Check::Unittest => output.lines().any(|l| {
            l.strip_prefix("Ran ")
                .and_then(|s| s.split_whitespace().next())
                .is_some_and(positive)
        }),
        Check::PytestVerbose | Check::Pytest => output
            .split_whitespace()
            .collect::<Vec<_>>()
            .windows(2)
            .any(|a| positive(a[0]) && a[1].trim_end_matches(',') == "passed"),
        Check::WebBuild | Check::NpmCi | Check::PnpmCi | Check::ElectronTsc => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn requires_real_runner_counters() {
        for text in [
            "all tests passed",
            "0 passing",
            "Tests: 0 passed, 0 total",
            "# pass 0",
            "No tests found",
        ] {
            assert!(!has_evidence(Check::Npm, text));
        }
        for text in [
            "Tests  5 passed (5)",
            "Tests: 1 passed, 1 total",
            "1 passing (1ms)",
            "# pass 2",
        ] {
            assert!(has_evidence(Check::Npm, text));
        }
        assert!(has_evidence(Check::Pytest, "=== 15 passed in 20s ==="));
        assert!(!has_evidence(Check::Unittest, "Ran 0 tests"));
    }
    #[test]
    fn electron_project_without_generic_test_script_gets_build_and_node_suite() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path();
        assert_eq!(detect(path), [Check::Missing]);
        fs::write(path.join("package.json"),r#"{"scripts":{"test:orders":"tsc -p tsconfig.electron.json && node --test tests/orders.test.mjs"}}"#).unwrap();
        fs::create_dir(path.join("tests")).unwrap();
        for name in ["package-lock.json", "tsconfig.electron.json"] {
            fs::write(path.join(name), "{}").unwrap();
        }
        assert_eq!(
            detect(path),
            [Check::NpmCi, Check::ElectronTsc, Check::NodeModules]
        );
    }

    #[tokio::test]
    #[ignore = "requires npm with TypeScript 5.9.2 cached and Node 22 or newer"]
    async fn isolated_electron_install_build_and_test() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("shop");
        fs::create_dir(&source).unwrap();
        let fixtures = [
            (
                "package.json",
                r#"{"name":"sample","private":true,"devDependencies":{"typescript":"5.9.2"}}"#,
            ),
            (".gitignore", "dist-electron/\nnode_modules/\n"),
            (
                "tsconfig.electron.json",
                r#"{"compilerOptions":{"target":"ES2022","module":"CommonJS","outDir":"dist-electron"},"include":["points.ts"]}"#,
            ),
            (
                "points.ts",
                "export const points=(n:number)=>Math.floor(n/10)",
            ),
            (
                "tests/points.test.mjs",
                "import assert from 'node:assert/strict';import {points} from '../dist-electron/points.js';assert.equal(points(425),42);",
            ),
        ];
        fs::create_dir(source.join("tests")).unwrap();
        for (path, contents) in fixtures {
            fs::write(source.join(path), contents).unwrap();
        }
        let output = tokio::process::Command::new("npm")
            .current_dir(&source)
            .args([
                "install",
                "--package-lock-only",
                "--offline",
                "--ignore-scripts",
                "--no-audit",
                "--no-fund",
            ])
            .output()
            .await
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        git::run(&source, &["init"]).await.unwrap();
        git::run(&source, &["add", "."]).await.unwrap();
        git::run(&source, &["commit", "-qm", "shop"]).await.unwrap();
        let head = git::baseline(&source).await.unwrap();
        git::init(tmp.path(), source.to_str().unwrap(), &head)
            .await
            .unwrap();
        let delivery = Delivery {
            directory: tmp
                .path()
                .canonicalize()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            head,
            round: 1,
            adopted: None,
            revisions: vec![],
            pending: std::collections::BTreeSet::new(),
            checks: vec![],
            checking: true,
            feedback: vec![],
            issue: None,
            ready: false,
        };
        for check in detect(&source) {
            let result = execute(&delivery, check).await.unwrap();
            assert_eq!(result.exit, Some(0), "{result:?}");
            assert_eq!(result.head, delivery.head);
        }
        assert!(!source.join("node_modules").exists());
        assert!(!source.join("dist-electron").exists());
    }
}
