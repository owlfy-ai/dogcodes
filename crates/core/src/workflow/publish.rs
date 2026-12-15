//! Explicit desktop-only export. A pinned commit, destination and branch are
//! the idempotency key. Never overwrite a remote branch, merge or deploy.
use super::{
    delivery::{adoptable, git},
    invalid,
};
use crate::{Core, CoreError};
use agent_domain::WorkflowId;
use agent_protocol::{ActorRef, workflow::Workflow};
use std::{path::Path, process::Stdio, time::Duration};
type Result<T> = std::result::Result<T, CoreError>;

fn github(origin: &str) -> Option<&str> {
    let path = [
        "https://github.com/",
        "git@github.com:",
        "ssh://git@github.com/",
    ]
    .iter()
    .find_map(|s| origin.strip_prefix(s))?;
    let path = path.strip_suffix(".git").unwrap_or(path);
    (path.matches('/').count() == 1
        && path.split('/').all(|s| {
            !s.is_empty()
                && s.len() <= 100
                && !s.starts_with(['-', '.'])
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        }))
    .then_some(path)
}
async fn gh(args: &[&str]) -> Result<String> {
    let mut cmd = tokio::process::Command::new("gh");
    cmd.args(args)
        .current_dir(std::env::temp_dir())
        .env("GH_HOST", "github.com")
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(path) = agent_runtime::current_path() {
        cmd.env("PATH", path);
    }
    let error = || invalid("GitHub request unavailable");
    let process = process_scope::OwnedChild::spawn_without_terminal(cmd).map_err(|_| error())?;
    let result = tokio::time::timeout(
        Duration::from_mins(1),
        process.quick_retirement().wait_with_output(65536),
    )
    .await
    .map_err(|_| error())?
    .map_err(|_| error())?;
    if !result.status.success() {
        return Err(error());
    }
    Ok(String::from_utf8_lossy(&result.stdout).trim().to_owned())
}
async fn draft(repo: &str, branch: &str, head: &str) -> Result<u32> {
    let existing = gh(&[
        "pr",
        "list",
        "--repo",
        repo,
        "--head",
        branch,
        "--state",
        "all",
        "--json",
        "headRefOid,headRepositoryOwner,number",
    ])
    .await?;
    let rows: Vec<serde_json::Value> =
        serde_json::from_str(&existing).map_err(|_| invalid("cannot confirm PR status"))?;
    if let Some(existing) = rows.iter().find(|r| {
        r["headRefOid"] == head
            && r["headRepositoryOwner"]["login"]
                .as_str()
                .is_some_and(|owner| {
                    repo.split('/')
                        .next()
                        .is_some_and(|name| name.eq_ignore_ascii_case(owner))
                })
    }) {
        return existing["number"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| invalid("invalid PR number"));
    }
    if !rows.is_empty() {
        return Err(invalid("PR head changed"));
    }
    let url = gh(&[
        "pr",
        "create",
        "--draft",
        "--repo",
        repo,
        "--head",
        branch,
        "--title",
        &format!("DogCodes · {}", &head[..12]),
        "--body",
        &format!("Verified candidate `{head}`. Review the diff and CI before merging."),
    ])
    .await?;
    url.strip_prefix(&format!("https://github.com/{repo}/pull/"))
        .and_then(|n| n.parse().ok())
        .ok_or_else(|| invalid("invalid draft URL"))
}

impl Core {
    pub(super) async fn publication_target(
        &self,
        id: &WorkflowId,
        version: u64,
        head: &str,
    ) -> Result<(Workflow, String)> {
        let w = self.workflow(id).await?;
        if w.actor != ActorRef::LocalUser
            || w.plan
                .delivery
                .as_ref()
                .is_some_and(|p| p.source_head.is_some())
            || w.version != version
            || !adoptable(&w, head)
            || w.desk.as_ref().and_then(|d| d.approved.as_deref()) != Some(head)
            || w.plan
                .supervision
                .as_ref()
                .is_none_or(|s| s.criteria.is_empty())
        {
            return Err(invalid("unverified publication"));
        }
        let path = self.delivery_project(&w.plan).await?;
        let origin = git::run(
            Path::new(&path),
            &["remote", "get-url", "--push", "--all", "origin"],
        )
        .await
        .map_err(invalid)?;
        let local = Path::new(&origin);
        if origin.chars().any(char::is_control)
            || github(&origin).is_none()
                && !(local.is_absolute()
                    && local.canonicalize().is_ok_and(|p| p == local)
                    && git::run(local, &["rev-parse", "--is-bare-repository"])
                        .await
                        .as_deref()
                        == Ok("true"))
        {
            return Err(invalid("unsupported publication destination"));
        }
        Ok((w, origin))
    }
    pub async fn publish_candidate(
        &self,
        id: &WorkflowId,
        version: u64,
        head: &str,
        origin: &str,
        open_pr: bool,
    ) -> Result<String> {
        Ok(self
            .export_revision(id, version, head, origin, open_pr)
            .await?
            .branch)
    }

    pub(super) async fn export_revision(
        &self,
        id: &WorkflowId,
        version: u64,
        head: &str,
        origin: &str,
        open_pr: bool,
    ) -> Result<agent_protocol::workflow::Publication> {
        let _lock = self.workflow_adoption.lock().await;
        let (w, actual) = self.publication_target(id, version, head).await?;
        if w.desk
            .as_ref()
            .is_some_and(|desk| desk.publication.is_some())
            || actual != origin
            || open_pr && github(origin).is_none()
        {
            return Err(invalid("publication target changed"));
        }
        let d = w
            .delivery
            .as_ref()
            .ok_or_else(|| invalid("missing workspace"))?;
        let db = git::db(d);
        let branch = format!("codex/dogcodes-{id}");
        let target = format!("refs/heads/{branch}");
        let remote = git::run(&db, &["ls-remote", "--refs", origin, &target])
            .await
            .map_err(invalid)?;
        if remote.is_empty() {
            git::run(
                &db,
                &[
                    "push",
                    "--porcelain",
                    &format!("--force-with-lease={target}:"),
                    origin,
                    &format!("{head}:{target}"),
                ],
            )
            .await
            .map_err(invalid)?;
        } else if remote != format!("{head}\t{target}") {
            return Err(invalid("remote branch changed"));
        }
        let pull_request = if open_pr {
            Some(
                draft(
                    github(origin).ok_or_else(|| invalid("not GitHub"))?,
                    &branch,
                    head,
                )
                .await?,
            )
        } else {
            None
        };
        Ok(agent_protocol::workflow::Publication {
            branch,
            head: head.into(),
            repository: github(origin).map(str::to_owned),
            pull_request,
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn destinations_are_exact() {
        assert_eq!(
            super::github("git@github.com:team/app.git"),
            Some("team/app")
        );
        for url in [
            "https://github.com.evil/a/b",
            "https://token@github.com/a/b",
            "git@github.com:../b",
            "https://github.com/a/b/c",
            "file:///tmp/site",
        ] {
            assert!(super::github(url).is_none());
        }
    }
}
