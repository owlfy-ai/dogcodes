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

pub(in crate::workflow) fn argv(check: Check) -> &'static [&'static str] {
    match check {
        Check::Flutter => &[
            "flutter",
            "test",
            "--no-pub",
            "--concurrency=2",
            "--reporter",
            "json",
        ],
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

pub(in crate::workflow) fn definition(check: Check, head: &str, env: &str) -> String {
    hex::encode(Sha256::digest(format!(
        "v1 {head} {env} {}",
        argv(check).join(" ")
    )))
}

pub(super) async fn execute(d: &Delivery, check: Check) -> Result<Verification, &'static str> {
    match execute_once(d, check, None).await {
        Err("broken_cargo_cache") => {
            // Never chmod stale project artifacts. Build once in an empty,
            // temporary target directory with exactly the same Cargo arguments.
            let target =
                tempfile::tempdir().map_err(|e| super::super::recovery::workspace_io(e))?;
            execute_once(d, check, Some(target.path())).await
        }
        result => result,
    }
}

fn broken_cache(stderr: &str) -> bool {
    let normalized = stderr.replace('\\', "/");
    normalized.contains("could not execute process")
        && normalized.contains("/target/debug/build/")
        && normalized.contains("/build-script-build")
        && normalized.contains("(never executed)")
        && normalized.contains("Permission denied (os error 13)")
}

async fn execute_once(
    d: &Delivery,
    check: Check,
    target: Option<&Path>,
) -> Result<Verification, &'static str> {
    let args = argv(check);
    if args.is_empty() {
        return Err("missing_test_command");
    }
    let dir = git::candidate(d);
    git::checkout(d, &dir, &d.head).await?;
    let flutter = if check == Check::Flutter {
        Some(
            crate::phone_use::acceptance::flutter_project(&dir)
                .await
                .map_err(|_| "dependency_setup_failed")?,
        )
    } else {
        None
    };
    let mut cmd = if flutter.is_some() {
        tokio::process::Command::new(crate::phone_use::acceptance::flutter())
    } else {
        tokio::process::Command::new(args[0])
    };
    cmd.current_dir(flutter.as_ref().map_or(dir.as_path(), |tmp| tmp.path()))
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
        "PUB_CACHE",
        "FLUTTER_ROOT",
    ] {
        if let Some(v) = std::env::var_os(var) {
            cmd.env(var, v);
        }
    }
    if let Some(path) = agent_runtime::current_path() {
        cmd.env("PATH", path);
    }
    if let Some(path) = target {
        cmd.env("CARGO_TARGET_DIR", path);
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
    if check == Check::Cargo
        && target.is_none()
        && exit == 101
        && broken_cache(&String::from_utf8_lossy(&output.stderr))
    {
        return Err("broken_cargo_cache");
    }
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if exit != 0
        && let Some(reason) = crate::workflow::recovery::environment_error(&text)
    {
        return Err(reason);
    }
    git::checkout(d, &dir, &d.head).await?;
    let text = if check == Check::Flutter {
        flutter_results(&text)
    } else {
        text
    };
    let unverified = exit == 0 && !has_evidence(check, &text);
    if d.round != 0 && unverified {
        return Err("missing_test_evidence");
    }
    Ok(Verification {
        screenshots: std::collections::BTreeMap::new(),
        cases: super::acceptance::record_markers(&text),
        round: d.round,
        head: d.head.clone(),
        check,
        definition: definition(check, &d.head, &environment()),
        command: args.join(" "),
        environment: environment(),
        at: chrono::Utc::now().timestamp_millis(),
        exit: (!unverified).then_some(exit),
        output: if check == Check::Cargo && exit != 0 {
            super::baseline::cargo_failures(&text).unwrap_or_else(|| diagnostic(&text, exit))
        } else {
            diagnostic(&text, exit)
        },
    })
}

// Keep a failing case even when hundreds of later successes push it out of the tail.
fn diagnostic(output: &str, exit: i32) -> String {
    let count = output.chars().count();
    if count <= 6000 {
        return output.to_owned();
    }
    if exit != 0
        && let Some(failure) = output
            .split_inclusive('\n')
            .scan(0, |offset, line| {
                let start = *offset;
                *offset += line.len();
                Some((start, line.trim_start()))
            })
            .find(|(_, s)| {
                s.starts_with("not ok ")
                    || s.starts_with("FAIL ")
                    || s.starts_with("✖ ")
                    || s.starts_with("FAILED ")
                    || s.starts_with("error:")
                    || s.contains("\"type\":\"error\"")
            })
            .map(|(start, _)| &output[start..])
        && failure.chars().count() > 6000
    {
        let excerpt: String = failure.chars().take(4000).collect();
        let tail: String = output.chars().skip(count - 1995).collect();
        return format!("{excerpt}\n...\n{tail}");
    }
    output.chars().skip(count - 6000).collect()
}

// Dart's JSON reporter separates names, results and skip flags by test id.
fn flutter_results(output: &str) -> String {
    let mut names = std::collections::HashMap::new();
    let mut lines = vec![];
    for line in output.lines() {
        let Ok(event) = serde_json::from_str::<serde_json::Value>(line) else {
            lines.push(format!("log: {line}"));
            continue;
        };
        match event["type"].as_str() {
            Some("testStart") => {
                let test = &event["test"];
                if let (Some(id), Some(name)) = (test["id"].as_u64(), test["name"].as_str()) {
                    names.insert(id, name.replace(['\n', '\r'], " "));
                }
            }
            Some("testDone")
                if event["result"] == "success"
                    && event["hidden"] == false
                    && event["skipped"] == false =>
            {
                if let Some(name) = event["testID"].as_u64().and_then(|id| names.remove(&id)) {
                    lines.push(format!("✔ {name}"));
                }
            }
            Some("error" | "print") => lines.push(format!("log: {line}")),
            _ => {}
        }
    }
    lines.join("\n")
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
        Check::Flutter => output.lines().any(|l| l.starts_with("✔ ")),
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
    fn flutter_results_match_only_completed_named_cases() {
        let results = flutter_results(
            r#"{"type":"testStart","test":{"id":2,"name":"DC01 preferences"}}
{"type":"testStart","test":{"id":3,"name":"DC02 skipped"}}
{"type":"testDone","testID":3,"result":"success","skipped":true,"hidden":false}
{"type":"testDone","testID":2,"result":"success","skipped":false,"hidden":false}"#,
        );
        assert_eq!(results, "✔ DC01 preferences");
        assert!(has_evidence(Check::Flutter, &results));
    }
    #[test]
    fn cargo_build_script_cache_is_distinct_from_denied_file_access() {
        let log = "could not execute process /temp/target/debug/build/example/build-script-build (never executed)\nPermission denied (os error 13)";
        assert!(super::broken_cache(log));
        assert!(!super::broken_cache("Permission denied (os error 13)"));
        assert!(!super::broken_cache(
            &log.replace("debug/build", "documents")
        ));
    }

    #[test]
    fn retains_an_early_failure_for_rework() {
        let text = format!(
            "ok 1 - hello\nnot ok 2 - regression\nexpected 42\n{}# fail 1",
            "通过\n".repeat(3000)
        );
        let result = diagnostic(&text, 1);
        assert!(result.starts_with("not ok 2"));
        assert!(result.contains("expected 42"));
        assert!(result.ends_with("# fail 1"));
        assert_eq!(result.chars().count(), 6000);
    }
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
    #[ignore = "build and run project suites in a private checkout of a trusted local Git HEAD"]
    async fn real_ui_project_prerequisites() {
        use agent_protocol::workflow::{Criterion, Requirement};
        let source = std::env::var("DOGCODES_TEST_PROJECT").unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let head = git::run(Path::new(&source), &["rev-parse", "HEAD"])
            .await
            .unwrap();
        git::init(tmp.path(), &source, &head).await.unwrap();
        let delivery = Delivery {
            test_profile: None,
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
            rework_owners: std::collections::BTreeSet::new(),
            feedback: vec![],
            issue: None,
            ready: false,
        };
        let root = git::candidate(&delivery);
        git::checkout(&delivery, &root, &delivery.head)
            .await
            .unwrap();
        let criteria = [Criterion {
            kind: Requirement::Ui,
            label: "Open the application".into(),
        }];
        let runtime = super::super::runtime::detect(&root, &criteria);
        let mut checks = detect(&root);
        super::super::acceptance::extend(&mut checks, &root, &criteria, runtime);
        println!("{} {runtime:?} {checks:?}", delivery.head);
        assert_eq!(checks.pop(), Some(Check::Acceptance));
        for check in checks {
            let result = execute(&delivery, check).await.unwrap();
            println!("{}: {:?}", result.command, result.exit);
            assert_eq!(result.exit, Some(0), "{}", result.output);
        }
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
        let head = git::source_head(&source).await.unwrap();
        git::init(tmp.path(), source.to_str().unwrap(), &head)
            .await
            .unwrap();
        let delivery = Delivery {
            test_profile: None,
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
            rework_owners: std::collections::BTreeSet::new(),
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
