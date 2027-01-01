//! Evidence for the *requested* behaviors. A green regression suite alone
//! cannot satisfy a feature requirement. Each `DCnn` must occur in a changed
//! test and in the runner's passing cases on this very integration commit.
use super::{Delivery, Verification, evidence, git, verify};
use agent_protocol::workflow::{Check, Criterion, NodeKind, Plan, Requirement, UiRuntime};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, path::Path, time::Duration};

pub(super) fn extend(
    checks: &mut Vec<Check>,
    root: &Path,
    criteria: &[Criterion],
    runtime: Option<UiRuntime>,
) {
    if criteria.is_empty() {
        return;
    }
    for check in checks.iter_mut() {
        *check = match check {
            Check::Go => Check::GoVerbose,
            Check::Unittest => Check::UnittestVerbose,
            Check::Pytest => Check::PytestVerbose,
            _ => continue,
        };
    }
    let ui_only = criteria
        .iter()
        .all(|c| matches!(c.kind, Requirement::Ui | Requirement::Explore));
    let mobile = matches!(runtime, Some(UiRuntime::Android | UiRuntime::Ios));
    if mobile && root.join("pubspec.yaml").is_file() && (root.join("test").is_dir() || !ui_only) {
        checks.retain(|c| !matches!(c, Check::Missing | Check::UnittestVerbose));
        checks.push(Check::Flutter);
    }
    if runtime.is_some() && ui_only {
        // Retain declared suites and real tests even for UI-only requests.
        let has_node = ["test", "tests", "__tests__"]
            .iter()
            .any(|d| root.join(d).is_dir())
            || std::fs::read_dir(root)
                .into_iter()
                .flatten()
                .flatten()
                .any(|entry| {
                    let name = entry.file_name();
                    let name = name.to_string_lossy();
                    name.contains(".test.")
                        || name.starts_with("test.")
                        || name.starts_with("test-")
                });
        checks.retain(|c| match c {
            Check::Missing => false,
            Check::Node => has_node,
            Check::UnittestVerbose => std::fs::read_dir(root.join("tests"))
                .into_iter()
                .flatten()
                .flatten()
                .any(|entry| {
                    entry.path().is_dir() || entry.path().extension().is_some_and(|ext| ext == "py")
                }),
            _ => true,
        });
    }
    if runtime.is_some()
        && !mobile
        && std::fs::read(root.join("package.json"))
            .ok()
            .and_then(|s| serde_json::from_slice::<serde_json::Value>(&s).ok())
            .is_some_and(|p| p["scripts"]["build"].is_string())
    {
        checks.push(Check::WebBuild);
    }
    checks.push(Check::Acceptance);
}

pub(super) fn definition(plan: &Plan, head: &str, environment: &str) -> String {
    let manifest =
        serde_json::json!({"head":head,"env":environment,"policy":"criteria-v1","plan":plan});
    hex::encode(Sha256::digest(manifest.to_string().as_bytes()))
}

pub(super) fn passed_case(line: &str, tag: &str) -> bool {
    let line = line.trim();
    let has_tag = line
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|s| s == tag);
    has_tag
        && !line.to_ascii_uppercase().contains("# SKIP")
        && !line.to_ascii_uppercase().contains("# TODO")
        && ((line.starts_with("ok ") && line.contains(" - "))
            || line.starts_with(['✔', '✓'])
            || line.starts_with("--- PASS: ")
            || line.ends_with(" ... ok")
            || line.split_whitespace().any(|s| s == "PASSED") && line.contains("::"))
}

pub(super) fn record_markers(text: &str) -> String {
    let mut seen = BTreeSet::new();
    for line in text.lines().filter(|l| l.contains("DC")) {
        for n in 1..=12 {
            let tag = format!("DC{n:02}");
            if passed_case(line, &tag) {
                seen.insert(tag);
            }
        }
    }
    seen.into_iter().collect::<Vec<_>>().join(" ")
}

async fn inspect(
    core: &std::sync::Arc<crate::Core>,
    d: &Delivery,
    p: &Plan,
    shots: &mut evidence::Shots,
) -> Result<Vec<String>, String> {
    let s = p.supervision.as_ref().ok_or("missing criteria")?;
    let mut results = vec![];
    let mut browser = vec![];
    let mut tests = BTreeSet::new();
    let start = &p.delivery.as_ref().ok_or("missing base")?.base;
    let diff = git::run(
        &git::db(d),
        &[
            "diff",
            "--name-only",
            "--no-renames",
            "-z",
            start,
            &d.head,
            "--",
        ],
    )
    .await?;
    let changed = diff.split_terminator('\0').collect::<BTreeSet<_>>();
    for rev in &d.revisions {
        if p.nodes
            .iter()
            .any(|n| n.id == rev.node && n.kind == NodeKind::Test)
        {
            tests.extend(rev.files.iter().filter(|f| changed.contains(f.as_str())));
        }
    }
    if tests.is_empty() || tests.len() > 128 {
        return Err("Expected changed test files from the test author".into());
    }
    if s.criteria
        .iter()
        .any(|c| matches!(c.kind, Requirement::Ui | Requirement::Explore))
        && !tests.iter().any(|p| p.as_str() == "tests/dogcodes-ui.json")
    {
        return Err("The test author must supply tests/dogcodes-ui.json on this candidate".into());
    }
    // Attribute missing test evidence to the changed tests. The criterion
    // label may name unrelated implementation files and misdirect repairs.
    let test_paths = tests
        .iter()
        .map(|p| p.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let mut markers = BTreeSet::new();
    for path in tests {
        let Ok(source) = git::run(&git::db(d), &["show", &format!("{}:{path}", d.head)]).await
        else {
            continue;
        };
        for word in source
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|s| s.len() == 4 && s.starts_with("DC"))
        {
            markers.insert(word.to_owned());
        }
    }
    for (i, c) in s.criteria.iter().enumerate() {
        let tag = format!("DC{:02}", i + 1);
        if !markers.contains(&tag) {
            return Err(format!(
                "{tag} missing in changed test files: {test_paths}. Add a named test for this criterion."
            ));
        }
        if matches!(c.kind, Requirement::Ui | Requirement::Explore) {
            browser.push(tag);
            continue;
        }
        let check = d.checks.iter().find(|v| {
            v.round == d.round
                && v.head == d.head
                && v.exit == Some(0)
                && !matches!(
                    v.check,
                    Check::NpmCi
                        | Check::PnpmCi
                        | Check::ElectronTsc
                        | Check::WebBuild
                        | Check::Acceptance
                )
                && v.cases.split_whitespace().any(|name| name == tag)
        });
        let Some(v) = check else {
            return Err(format!("No passing named test for {tag}: {test_paths}"));
        };
        results.push(format!("{tag} {} · {}", c.label, v.command));
    }
    if !browser.is_empty() {
        if let Some(runtime) = p.delivery.as_ref().and_then(|p| p.ui_runtime) {
            results.extend(ui(core, d, p, runtime, &browser, shots).await?);
        } else {
            results.extend(
                crate::browser_use::acceptance::verify(
                    &core.browser_use,
                    &p.project_id,
                    &git::candidate(d),
                    &browser,
                )
                .await?,
            );
        }
    }
    Ok(results)
}

fn preserves_assertions(old: &[serde_json::Value], new: &[serde_json::Value]) -> bool {
    fn expected(case: &serde_json::Value) -> impl Iterator<Item = &str> {
        case["steps"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|s| s["action"] == "expect")
            .filter_map(|s| s["text"].as_str())
    }
    old.iter().all(|first| {
        new.iter()
            .find(|case| case["id"] == first["id"])
            .is_some_and(|case| {
                let mut remaining = expected(case);
                expected(first).all(|text| remaining.any(|current| current == text))
            })
    })
}

async fn ui(
    core: &std::sync::Arc<crate::Core>,
    d: &Delivery,
    p: &Plan,
    runtime: UiRuntime,
    tags: &[String],
    shots: &mut evidence::Shots,
) -> Result<Vec<String>, String> {
    use agent_protocol::workflow::Device;
    let root = git::candidate(d);
    let criteria = &p.supervision.as_ref().ok_or("missing criteria")?.criteria;
    if super::runtime::detect(&root, criteria) != Some(runtime) {
        return Err(
            "Candidate changed the approved UI runtime. Restore the project runtime.".into(),
        );
    }
    let file = root.join("tests/dogcodes-ui.json");
    if file.canonicalize().ok().as_ref() != Some(&file)
        || !file
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= 65536)
    {
        return Err("Invalid tests/dogcodes-ui.json".into());
    }
    let cases: Vec<serde_json::Value> = serde_json::from_slice(
        &tokio::fs::read(&file)
            .await
            .map_err(|_| "Missing UI cases")?,
    )
    .map_err(|_| "Invalid UI case format")?;
    if cases.len() != tags.len() || !tags.iter().all(|id| cases.iter().any(|c| c["id"] == *id)) {
        return Err("UI cases do not cover the approved criteria".into());
    }
    // A retry may fix stale selectors, but must still demonstrate the original outcomes.
    for previous in d
        .checks
        .iter()
        .filter(|v| v.round < d.round && !v.screenshots.is_empty())
    {
        let old = git::run(
            &git::db(d),
            &["show", &format!("{}:tests/dogcodes-ui.json", previous.head)],
        )
        .await?;
        let original: Vec<serde_json::Value> =
            serde_json::from_str(&old).map_err(|_| "Invalid original UI cases")?;
        if !preserves_assertions(&original, &cases) {
            return Err("UI retry removed or changed a required visible assertion. Restore the original expected text and fix the implementation.".into());
        }
    }
    let device = match runtime {
        UiRuntime::Android | UiRuntime::Ios => Device::Phone,
        UiRuntime::Electron => Device::Computer,
        _ => Device::Browser,
    };
    let _reservation = core.workflow_devices.reserve([device].into()).await;
    let stage = evidence::Staging::create(&root)?;
    let goals = criteria
        .iter()
        .enumerate()
        .filter(|(_, c)| c.kind == Requirement::Explore)
        .map(|(i, c)| (format!("DC{:02}", i + 1), c.label.clone()))
        .collect::<std::collections::BTreeMap<_, _>>();
    for c in &cases {
        if goals.contains_key(c["id"].as_str().unwrap_or_default())
            != c["steps"].as_array().is_some_and(Vec::is_empty)
        {
            return Err("Only approved explore cases require empty steps".into());
        }
    }
    let run = async {
        match device {
            Device::Computer => crate::computer_use::acceptance::verify(core, &root, &cases).await,
            Device::Phone => crate::phone_use::acceptance::verify(core, &root, &cases).await,
            Device::Browser => {
                crate::browser_use::acceptance::verify_runtime(
                    &core.browser_use,
                    &p.project_id,
                    &root,
                    tags,
                    Some(runtime),
                )
                .await
            }
        }
    };
    let policy = p.supervision.as_ref().ok_or("missing criteria")?;
    let outcome = super::super::exploration::scope(
        core,
        crate::workflow::BotProfile {
            takeover: crate::workflow::runtime::Takeover::Approved(
                policy
                    .backup_executor
                    .iter()
                    .chain(&policy.takeover_executors)
                    .cloned()
                    .collect(),
            ),
            executor: Some(policy.executor.clone()),
            model: policy.model.clone(),
            thinking: policy.thinking.clone(),
            ..Default::default()
        },
        goals,
        super::super::journey::run(core, p, d.test_profile.as_ref(), run),
    )
    .await;
    let images = stage.collect(d, tags, shots).await;
    let rows = outcome?;
    images?;
    if shots.len() != tags.len() {
        return Err("unavailable: screenshot missing".into());
    }
    Ok(rows)
}

pub(super) async fn execute(
    core: &std::sync::Arc<crate::Core>,
    d: &Delivery,
    p: &Plan,
) -> Result<Verification, &'static str> {
    let dir = git::candidate(d);
    git::checkout(d, &dir, &d.head).await?;
    let runtime = p.delivery.as_ref().and_then(|p| p.ui_runtime);
    let mut screenshots = evidence::Shots::new();
    let limit = if matches!(runtime, Some(UiRuntime::Android | UiRuntime::Ios)) {
        Duration::from_mins(15)
    } else {
        Duration::from_mins(4)
    };
    let outcome = tokio::time::timeout(limit, inspect(core, d, p, &mut screenshots))
        .await
        .map_err(|_| "test_timeout")?;
    git::checkout(d, &dir, &d.head).await?;
    let (exit, output) = match outcome {
        Ok(rows) => (Some(0), rows.join("\n")),
        // No process exit means an environment problem. Keep the redacted diagnostic
        // in the check history and allow recheck without spending a repair turn.
        Err(reason) if reason.starts_with("unavailable:") => (None, reason),
        Err(reason) if reason.contains("Browser access disabled") => {
            return Err("browser_disabled");
        }
        Err(reason)
            if reason.contains("Chromium unavailable")
                || reason.contains("preview unavailable") =>
        {
            return Err("browser_unavailable");
        }
        Err(reason) => (Some(1), reason),
    };
    let mut environment = verify::environment();
    if let Some(profile) = &d.test_profile {
        let bytes = serde_json::to_vec(profile).map_err(|_| "invalid_test_profile")?;
        environment.push_str(" fixture=");
        environment.push_str(&hex::encode(Sha256::digest(bytes)));
    }
    Ok(Verification {
        screenshots,
        round: d.round,
        head: d.head.clone(),
        check: Check::Acceptance,
        definition: definition(p, &d.head, &environment),
        command: "DogCodes acceptance".into(),
        environment,
        at: chrono::Utc::now().timestamp_millis(),
        exit,
        output,
        cases: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retry_can_retarget_but_not_weaken_an_assertion() {
        let case = |sel: &str, text: &str| serde_json::json!({"id":"DC01","steps":[{"action":"expect","selector":sel,"text":text}]});
        let original = [case("p", "macOS and Windows")];
        assert!(preserves_assertions(
            &original,
            &[case("output", "macOS and Windows")]
        ));
        assert!(!preserves_assertions(&original, &[case("p", "macOS")]));
        assert!(!preserves_assertions(&original, &[]));
    }
    #[test]
    fn tags_must_be_passing_not_skipped_or_unrelated() {
        assert_eq!(
            record_markers(
                "ok 1 - DC01 balance\nnot ok 2 - DC02\nok 3 - DC03 # SKIP\n# DC04\n✔ DC05 checkout\ntest dc::DC06 ... ok\n--- PASS: Test_DC07 (0.02s)\norders.py::test_DC08 PASSED"
            ),
            "DC01 DC05 DC06 DC07 DC08"
        );
    }
}
