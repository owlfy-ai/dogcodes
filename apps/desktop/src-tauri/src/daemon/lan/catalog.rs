//! Local projections only. Never forward daemon RPCs or return raw Core records.
use super::{
    Core, Error, Grant, Result, Scope, chat,
    wire::{HistoryTask, Message, Reply, Task},
};
use agent_protocol::{BootstrapSnapshot, ProjectSummary};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub(super) struct Project {
    pub id: String,
    pub name: String,
    pub version: u64,
}
fn allowed(project: &ProjectSummary) -> bool {
    project.target_id.is_none() && project.display_name != agent_domain::SCRATCH_PROJECT_NAME
}
pub(super) async fn snapshot(core: &Core) -> Result<BootstrapSnapshot> {
    core.bootstrap().await.map_err(|_| Error::Storage)
}
pub(super) fn projects(snapshot: &BootstrapSnapshot) -> impl Iterator<Item = Project> + '_ {
    snapshot
        .projects
        .iter()
        .filter(|p| allowed(p))
        .map(|p| Project {
            id: p.project_id.as_str().into(),
            name: p.display_name.clone(),
            version: p.stream_version,
        })
}

pub(super) fn permits(grant: &Grant, project: &Project) -> bool {
    match &grant.scope {
        Scope::All => true,
        Scope::Single(original) => original == project,
    }
}

// Bound each page to fit one Noise frame, even for long Unicode project names.
pub(super) async fn list(core: &Core, grant: &Grant, name: &str, offset: usize) -> Result<Reply> {
    const PAGE: usize = 64;
    let snapshot = snapshot(core).await?;
    let mut visible = projects(&snapshot)
        .filter(|p| permits(grant, p))
        .skip(offset);
    let mut approved = vec![];
    let page = visible
        .by_ref()
        .take(PAGE)
        .map(|mut p| {
            if !grant.all_projects && grant.can_operate(&p) {
                approved.push(p.id.clone());
            }
            p.name = excerpt(&p.name, 120);
            p
        })
        .collect();
    let next = visible.next().map(|_| offset + PAGE);
    Ok(Reply::Catalog {
        approved,
        chat: grant.all_projects,
        messages: grant.messages,
        name: name.to_owned(),
        projects: page,
        next,
    })
}

pub(super) async fn read(
    core: &Core,
    grant: &Grant,
    project: &str,
    task: Option<String>,
    asking: Option<u64>,
) -> Result<Reply> {
    let snapshot = snapshot(core).await?;
    let selected = projects(&snapshot)
        .find(|p| p.id == project && permits(grant, p))
        .ok_or(Error::Denied)?;
    let chat = grant.can_operate(&selected);
    // New per-project grants expose the catalog only until approval.
    let visible = chat || grant.approved.is_none();
    let mut tasks = snapshot
        .tasks
        .iter()
        .filter(|t| visible && t.project_id.as_str() == project && t.working_directory.is_none());
    if let Some(id) = task {
        if !visible || !grant.messages {
            return Err(Error::Denied);
        }
        let task = tasks
            .find(|t| t.task_id.as_str() == id)
            .ok_or(Error::Denied)?;
        let items = core
            .timeline(&task.task_id)
            .await
            .map_err(|_| Error::Denied)?;
        let mut messages = items
            .iter()
            .rev()
            .filter(|m| {
                m.task_id == task.task_id
                    && matches!(m.kind.as_str(), "user_message" | "assistant_message")
            })
            .take(8)
            .map(|m| Message {
                user: m.kind == "user_message",
                text: excerpt(&m.text, 900),
            })
            .collect::<Vec<_>>();
        messages.reverse();
        return Ok(Reply::Messages(messages));
    }
    let mut recent: Vec<_> = tasks.rev().collect();
    recent.sort_by_key(|t| std::cmp::Reverse(t.updated_at));
    Ok(Reply::Project {
        asking: asking == Some(selected.version),
        chat,
        agents: if chat {
            chat::agents(core, &snapshot).await?
        } else {
            vec![]
        },
        name: excerpt(&selected.name, 120),
        messages: visible && grant.messages,
        tasks: recent
            .into_iter()
            .take(50)
            .map(|t| Task {
                owned: chat::owns(grant, &selected, t.task_id.as_str()),
                id: t.task_id.as_str().into(),
                title: excerpt(&t.title, 120),
                running: t.active_primary_run.is_some(),
            })
            .collect(),
    })
}

pub(super) fn excerpt(text: &str, limit: usize) -> String {
    let mut chars = text.chars();
    let mut s = chars.by_ref().take(limit).collect::<String>();
    if chars.next().is_some() {
        s.push('…');
    }
    s
}

// One bounded page across the host, not one poll for each visible project.
// Strip paths, account/installation IDs and any tasks outside the grant.
pub(super) async fn history(core: &Core, grant: &Grant, offset: usize) -> Result<Reply> {
    const PAGE: usize = 128;
    let snapshot = snapshot(core).await?;
    let visible = projects(&snapshot)
        .filter(|p| permits(grant, p) && (grant.can_operate(p) || grant.approved.is_none()))
        .map(|p| (p.id.clone(), p))
        .collect::<std::collections::BTreeMap<_, _>>();
    let mut tasks = snapshot
        .tasks
        .iter()
        .filter_map(|t| {
            let p = visible.get(t.project_id.as_str())?;
            if t.working_directory.is_some() {
                return None;
            }
            Some((t, p))
        })
        .skip(offset);
    let page = tasks
        .by_ref()
        .take(PAGE)
        .map(|(t, p)| HistoryTask {
            project: p.id.clone(),
            id: t.task_id.to_string(),
            title: excerpt(&t.title, 120),
            provider: t
                .active_primary_run
                .as_ref()
                .map(|r| &r.executor)
                .or(t.last_turn_executor.as_ref())
                .unwrap_or(&t.preferred_executor)
                .provider_id
                .to_string(),
            version: t.stream_version,
            updated: t.updated_at.map(|v| v.to_rfc3339()),
            running: t.active_primary_run.is_some(),
            accessible: chat::accessible(grant, p, t.task_id.as_str()),
            forked_from: t
                .forked_from
                .as_ref()
                .filter(|id| {
                    snapshot.tasks.iter().any(|parent| {
                        parent.task_id == **id
                            && parent.project_id == t.project_id
                            && parent.working_directory.is_none()
                    })
                })
                .map(ToString::to_string),
        })
        .collect();
    Ok(Reply::History {
        tasks: page,
        next: tasks.next().map(|_| offset + PAGE),
    })
}
