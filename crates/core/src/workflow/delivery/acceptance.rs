//! Evidence for the *requested* behaviors. A green regression suite alone
//! cannot satisfy a feature requirement. Each `DCnn` must occur in a changed
//! test and in the runner's passing cases on this very integration commit.
use super::{Delivery, Verification, git, verify};
use agent_protocol::workflow::{Check, Criterion, NodeKind, Plan, Requirement};
use sha2::{Digest, Sha256};
use std::{collections::BTreeSet, path::Path, time::Duration};

pub(super) fn extend(checks: &mut Vec<Check>, root: &Path, criteria: &[Criterion]) {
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
    if criteria.iter().any(|c| c.kind == Requirement::Ui)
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

async fn inspect(core: &crate::Core, d: &Delivery, p: &Plan) -> Result<Vec<String>, String> {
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
            return Err(format!("{tag} missing in changed test files: {}", c.label));
        }
        if c.kind == Requirement::Ui {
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
            return Err(format!("No passing named test for {tag}: {}", c.label));
        };
        results.push(format!("{tag} {} · {}", c.label, v.command));
    }
    if !browser.is_empty() {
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
    Ok(results)
}

pub(super) async fn execute(
    core: &crate::Core,
    d: &Delivery,
    p: &Plan,
) -> Result<Verification, &'static str> {
    let dir = git::candidate(d);
    git::checkout(d, &dir, &d.head).await?;
    let outcome = tokio::time::timeout(Duration::from_mins(4), inspect(core, d, p))
        .await
        .map_err(|_| "test_timeout")?;
    git::checkout(d, &dir, &d.head).await?;
    let (exit, output) = match outcome {
        Ok(rows) => (0, rows.join("\n")),
        Err(reason) if reason.contains("Browser access disabled") => {
            return Err("browser_disabled");
        }
        Err(reason)
            if reason.contains("Chromium unavailable")
                || reason.contains("preview unavailable") =>
        {
            return Err("browser_unavailable");
        }
        Err(reason) => (1, reason),
    };
    let environment = verify::environment();
    Ok(Verification {
        round: d.round,
        head: d.head.clone(),
        check: Check::Acceptance,
        definition: definition(p, &d.head, &environment),
        command: "DogCodes acceptance".into(),
        environment,
        at: chrono::Utc::now().timestamp_millis(),
        exit: Some(exit),
        output,
        cases: String::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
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
