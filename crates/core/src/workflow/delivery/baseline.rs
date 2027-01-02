//! Round zero runs in the isolated base and cannot satisfy candidate checks.
use super::{Delivery, Plan, Verification};
use agent_protocol::workflow::Check;
pub(super) fn next(plan: &Plan, d: &Delivery) -> Option<Check> {
    let policy = plan.delivery.as_ref()?;
    if d.round != 1
        || !d.revisions.is_empty()
        || d.head != policy.base
        || !policy.checks.contains(&Check::Acceptance)
        || d.checks.iter().any(|c| c.round == 0 && c.exit != Some(0))
    {
        return None;
    }
    policy.checks.iter().copied().find(|c| {
        !matches!(c, Check::Acceptance | Check::Missing)
            && !d.checks.iter().any(|v| v.round == 0 && v.check == *c)
    })
}
// Cargo writes test failures to stdout and build noise to stderr. Preserve
// every failing name and assertion independently of the diagnostic tail.
pub(super) fn cargo_failures(text: &str) -> Option<String> {
    let mut names = text
        .lines()
        .filter_map(|l| l.strip_prefix("test ")?.strip_suffix(" ... FAILED"))
        .collect::<Vec<_>>();
    let mut targets = text
        .lines()
        .filter(|l| l.starts_with("error:"))
        .collect::<Vec<_>>();
    let count = text
        .lines()
        .filter(|l| l.starts_with("test result: FAILED."))
        .map(|l| {
            l.split_once(" passed; ")?
                .1
                .split_once(" failed")?
                .0
                .parse::<usize>()
                .ok()
        })
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .try_fold(0usize, usize::checked_add)?;
    if names.is_empty()
        || count != names.len()
        || targets.is_empty()
        || targets
            .iter()
            .any(|l| !l.starts_with("error: test failed, to rerun pass "))
    {
        return None;
    }
    names.sort_unstable();
    targets.sort_unstable();
    let mut failures = Vec::new();
    for name in names {
        let (_, body) = text.split_once(&format!("---- {name} stdout ----"))?;
        let (_, panic) = body.split_once(" panicked at ")?;
        let assertion = panic.split("\n\n").next()?.trim();
        if assertion.is_empty() || assertion.contains(" stdout ----") {
            return None;
        }
        failures.push(format!("FAILED {name} {assertion:?}"));
    }
    failures.extend(targets.into_iter().map(|l| format!("FAILED {l}")));
    let summary = failures.join("\n");
    (summary.len() < 5000).then_some(summary)
}

pub(super) fn failed_cases(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(str::trim)
        .filter_map(|line| {
            if let Some(s) = line.strip_prefix("not ok ") {
                return s.split_once(" - ").map(|(_, name)| name);
            }
            ["FAILED ", "FAIL ", "✖ ", "--- FAIL: "]
                .iter()
                .find_map(|prefix| line.strip_prefix(prefix))
        })
        .filter(|s| !s.trim().is_empty())
}
#[cfg(test)]
fn failed_case(text: &str) -> Option<&str> {
    failed_cases(text).next()
}
fn only_previous(before: &str, after: &str) -> bool {
    let known = failed_cases(before).collect::<std::collections::BTreeSet<_>>();
    let mut failures = failed_cases(after).peekable();
    failures.peek().is_some() && failures.all(|f| known.contains(f))
}
pub(super) fn repeated(d: &Delivery, result: &Verification) -> bool {
    if result.exit.is_none() || result.exit == Some(0) || result.check == Check::Acceptance {
        return false;
    }
    d.checks.iter().any(|v| {
        v.round == 0
            && v.check == result.check
            && v.environment == result.environment
            && v.exit == result.exit
            && v.command == result.command
            && if result.check == Check::Cargo {
                v.output.starts_with("FAILED ") && v.output == result.output
            } else {
                !v.output.contains("\n...\n")
                    && !result.output.contains("\n...\n")
                    && only_previous(&v.output, &result.output)
            }
    })
}
#[cfg(test)]
mod tests {
    #[test]
    fn cargo_compares_assertions_and_rejects_incomplete_logs() {
        let log = "test a ... FAILED\n---- a stdout ----\nthread 'a' (1) panicked at src/x.rs:1:\nwrong\n\ntest result: FAILED. 1 passed; 1 failed;\nerror: test failed, to rerun pass `-p lib`";
        let sig = super::cargo_failures(log).unwrap();
        assert_eq!(
            Some(sig.clone()),
            super::cargo_failures(&log.replace("(1)", "(2)"))
        );
        assert_ne!(
            Some(sig),
            super::cargo_failures(&log.replace("wrong", "other"))
        );
        assert!(super::cargo_failures(&log.replace("1 failed", "2 failed")).is_none());
        assert!(super::cargo_failures(&format!("{log}\nerror: build failed")).is_none());
    }
    #[test]
    fn compare_by_name_not_order() {
        assert_eq!(
            super::failed_case("not ok 56 - timeout"),
            super::failed_case("not ok 2 - timeout")
        );
        assert_eq!(super::failed_case("no tests"), None);
        let old = "not ok 1 - old";
        assert!(super::only_previous(old, "not ok 9 - old"));
        assert!(!super::only_previous(
            old,
            "not ok 1 - old\nnot ok 2 - regression"
        ));
        assert!(!super::only_previous(old, "unavailable"));
    }
}
