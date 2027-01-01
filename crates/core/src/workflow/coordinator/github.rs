//! Read-only GitHub triggers. Only the local origin's pinned commit.
use super::{Result, invalid};
use crate::workflow::{bot::clip, delivery::git};
use agent_protocol::workflow::{Observation, PrTarget, Trigger};
use serde_json::Value;
use std::{fmt::Write as _, path::Path, process::Stdio, time::Duration};

pub(in crate::workflow) fn valid(pr: &PrTarget) -> bool {
    pr.number > 0
        && i32::try_from(pr.number).is_ok()
        && pr.repository.matches('/').count() == 1
        && pr.repository.split('/').all(|s| {
            !s.is_empty()
                && s.len() <= 100
                && !s.starts_with(['.', '-'])
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
}
pub(super) async fn check_origin(path: &str, pr: &PrTarget) -> Result<()> {
    let url = git::run(Path::new(path), &["remote", "get-url", "origin"])
        .await
        .map_err(invalid)?;
    let repo = [
        "https://github.com/",
        "git@github.com:",
        "ssh://git@github.com/",
    ]
    .iter()
    .find_map(|prefix| url.strip_prefix(prefix));
    if !valid(pr)
        || !repo.is_some_and(|name| {
            name.trim_end_matches('/')
                .strip_suffix(".git")
                .unwrap_or(name.trim_end_matches('/'))
                .eq_ignore_ascii_case(&pr.repository)
        })
    {
        return Err(invalid("github_origin_mismatch"));
    }
    Ok(())
}
pub(super) fn matches(pr: &PrTarget, o: &Observation) -> bool {
    match pr.trigger {
        Trigger::Green => o.state == "green",
        Trigger::Feedback => o.state == "feedback",
        Trigger::Settled => matches!(o.state.as_str(), "green" | "feedback"),
    }
}
const QUERY: &str = r"query($owner:String!,$name:String!,$number:Int!){
repository(owner:$owner,name:$name){pullRequest(number:$number){
state isDraft headRefOid reviewDecision mergeable
reviews(last:5,states:[CHANGES_REQUESTED]){nodes{body}}
reviewThreads(first:50){pageInfo{hasNextPage} nodes{isResolved isOutdated comments(last:1){nodes{body}}}}
commits(last:1){nodes{commit{oid statusCheckRollup{state contexts(first:50){nodes{
... on CheckRun{name conclusion status}
... on StatusContext{context state}
}}}}}}
}}}";

pub(in crate::workflow) async fn fetch(pr: &PrTarget, head: &str) -> Option<Observation> {
    fetch_mode(pr, head, false).await
}
/// A draft may have completed CI even though it cannot trigger a watched workflow.
pub(in crate::workflow) async fn fetch_mode(
    pr: &PrTarget,
    head: &str,
    include_drafts: bool,
) -> Option<Observation> {
    let (owner, name) = pr.repository.split_once('/')?;
    let mut cmd = tokio::process::Command::new("gh");
    cmd.args([
        "api",
        "graphql",
        "--hostname",
        "github.com",
        "-f",
        &format!("query={QUERY}"),
        "-f",
        &format!("owner={owner}"),
        "-f",
        &format!("name={name}"),
        "-F",
        &format!("number={}", pr.number),
    ])
    .current_dir(std::env::temp_dir())
    .env("GH_PROMPT_DISABLED", "1")
    .env("GH_NO_UPDATE_NOTIFIER", "1")
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    if let Some(path) = agent_runtime::current_path() {
        cmd.env("PATH", path);
    }
    let child = process_scope::OwnedChild::spawn_without_terminal(cmd).ok()?;
    let out = tokio::time::timeout(
        Duration::from_secs(30),
        child.quick_retirement().wait_with_output(2 * 1024 * 1024),
    )
    .await
    .ok()?
    .ok()?;
    if !out.status.success() {
        return None;
    }
    let data: Value = serde_json::from_slice(&out.stdout).ok()?;
    if !data["errors"].is_null() {
        return None;
    }
    parse_mode(
        &data["data"]["repository"]["pullRequest"],
        head,
        include_drafts,
    )
}

#[cfg(test)]
fn parse(pr: &Value, base: &str) -> Option<Observation> {
    parse_mode(pr, base, false)
}
pub(in crate::workflow) fn parse_mode(
    pr: &Value,
    base: &str,
    include_drafts: bool,
) -> Option<Observation> {
    let head = pr["headRefOid"].as_str()?;
    let commit = &pr["commits"]["nodes"][0]["commit"];
    if commit["oid"] != head {
        return None;
    }
    let ci = &commit["statusCheckRollup"];
    let status = ci["state"].as_str().unwrap_or("NO_CHECKS");
    let review = pr["reviewDecision"].as_str().unwrap_or("NONE");
    let mut details = format!("CI {status} · review {review}");
    let mut cancelled = false;
    let mut failed = false;
    let mut feedback = review == "CHANGES_REQUESTED" || pr["mergeable"] == "CONFLICTING";
    if pr["mergeable"] == "CONFLICTING" {
        details.push_str(" · merge conflict");
    }
    for check in ci["contexts"]["nodes"].as_array().into_iter().flatten() {
        let name = check["name"]
            .as_str()
            .or_else(|| check["context"].as_str())?;
        let state = check["conclusion"]
            .as_str()
            .or_else(|| check["state"].as_str())
            .unwrap_or("PENDING");
        cancelled |= matches!(state, "CANCELLED" | "STALE");
        failed |= matches!(
            state,
            "ERROR" | "FAILURE" | "TIMED_OUT" | "ACTION_REQUIRED" | "STARTUP_FAILURE"
        );
        if !matches!(state, "SUCCESS" | "NEUTRAL" | "SKIPPED") {
            let _ = write!(details, "\n{} {state}", clip(name, 100));
        }
    }
    if review == "CHANGES_REQUESTED" {
        for r in pr["reviews"]["nodes"].as_array()?.iter().rev() {
            let _ = write!(details, "\n{}", clip(r["body"].as_str()?, 500));
        }
    }
    for t in pr["reviewThreads"]["nodes"].as_array()? {
        if !t["isResolved"].as_bool()? && !t["isOutdated"].as_bool()? {
            feedback = true;
            let _ = write!(
                details,
                "\n{}",
                clip(t["comments"]["nodes"][0]["body"].as_str()?, 500)
            );
        }
    }
    let state = if head != base {
        "pr_head_changed"
    } else if pr["state"].as_str()? != "OPEN" {
        "pr_closed"
    } else if pr["isDraft"].as_bool()? && !include_drafts {
        "pending"
    } else if feedback || failed || !cancelled && matches!(status, "ERROR" | "FAILURE") {
        "feedback"
    } else if pr["reviewThreads"]["pageInfo"]["hasNextPage"].as_bool()? {
        "pr_incomplete"
    } else if status == "SUCCESS" && !cancelled {
        "green"
    } else {
        "pending"
    };
    Some(Observation {
        state: state.into(),
        head: head.into(),
        details: clip(&details, 1800),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn pinned_review_and_ci() {
        let mut pr = json!({"state":"OPEN","isDraft":false,"headRefOid":"abc","commits":{"nodes":[{"commit":{"oid":"abc","statusCheckRollup":{"state":"PENDING"}}}]},"reviewThreads":{"pageInfo":{"hasNextPage":false},"nodes":[]}});
        let mut target = PrTarget {
            repository: "dogcodes/app".into(),
            number: 4,
            trigger: Trigger::Feedback,
        };
        assert!(valid(&target));
        assert_eq!(parse(&pr, "abc").unwrap().state, "pending");
        pr["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"] = json!("FAILURE");
        assert!(matches(&target, &parse(&pr, "abc").unwrap()));
        pr["isDraft"] = json!(true);
        assert!(!matches(&target, &parse(&pr, "abc").unwrap()));
        assert_eq!(
            super::parse_mode(&pr, "abc", true).unwrap().state,
            "feedback"
        );
        pr["isDraft"] = json!(false);
        pr["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"] =
            json!({"nodes":[{"name":"lint","conclusion":"CANCELLED"}]});
        assert!(!matches(&target, &parse(&pr, "abc").unwrap()));
        pr["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"] = Value::Null;
        pr["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"] = json!("SUCCESS");
        assert!(!matches(&target, &parse(&pr, "abc").unwrap()));
        pr["reviewThreads"]["nodes"] = json!([{"isResolved":false,"isOutdated":false,"comments":{"nodes":[{"body":"missing validation"}]}}]);
        let o = parse(&pr, "abc").unwrap();
        assert!(matches(&target, &o) && o.details.contains("missing validation"));
        assert_eq!(parse(&pr, "other").unwrap().state, "pr_head_changed");
        target.repository = "x/../test".into();
        assert!(!valid(&target));
    }
}
