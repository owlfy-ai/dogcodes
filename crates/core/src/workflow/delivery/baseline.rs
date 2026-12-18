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
fn failed_cases(text: &str) -> impl Iterator<Item = &str> {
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
pub(super) fn failed_case(text: &str) -> Option<&str> {
    failed_cases(text).next()
}
fn only_previous(before: &str, after: &str) -> bool {
    let known = failed_cases(before).collect::<std::collections::BTreeSet<_>>();
    let mut failures = failed_cases(after).peekable();
    failures.peek().is_some() && failures.all(|f| known.contains(f))
}
pub(super) fn repeated(d: &Delivery, result: &Verification) -> bool {
    d.checks.iter().any(|v| {
        v.round == 0
            && v.check == result.check
            && v.environment == result.environment
            && v.exit == result.exit
            && v.command == result.command
            && only_previous(&v.output, &result.output)
    })
}
#[cfg(test)]
mod tests {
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
