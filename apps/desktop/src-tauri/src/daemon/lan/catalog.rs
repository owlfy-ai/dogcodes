//! Only host-owned projects and explicitly shared SSH targets. Never forward daemon RPCs or return raw Core records.
use super::{
    Core, Error, Grant, Result, chat,
    wire::{HistoryTask, Reply},
};
use agent_protocol::{BootstrapSnapshot, ProjectSummary};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub(super) struct Project {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<agent_domain::TargetId>,
    pub id: String,
    pub name: String,
    pub version: u64,
}
fn allowed(project: &ProjectSummary) -> bool {
    project.display_name != agent_domain::SCRATCH_PROJECT_NAME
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
            target: p.target_id.clone(),
            id: p.project_id.as_str().into(),
            name: p.display_name.clone(),
            version: p.stream_version,
        })
}

// Bound each page to fit one Noise frame, even for long Unicode project names.
pub(super) async fn list(core: &Core, grant: &Grant, name: &str, offset: usize) -> Result<Reply> {
    const PAGE: usize = 64;
    let snapshot = snapshot(core).await?;
    let mut visible = projects(&snapshot)
        .filter(|p| p.target.is_none() || grant.can_operate(p))
        .skip(offset);
    let mut approved = vec![];
    let page: Vec<Project> = visible
        .by_ref()
        .take(PAGE)
        .map(|mut p| {
            if (!grant.all_projects || p.target.is_some()) && grant.can_operate(&p) {
                approved.push(p.id.clone());
            }
            p.name = excerpt(&p.name, 120);
            p
        })
        .collect();
    let next = visible.next().map(|_| offset + PAGE);
    // Expose only aliases for explicitly shared targets on this page.
    let mut targets = std::collections::BTreeMap::new();
    if page.iter().any(|p| p.target.is_some())
        && let Ok(saved) = core.execution_targets().await
    {
        for host in saved.targets.targets {
            if page
                .iter()
                .any(|p| p.target.as_ref() == Some(&host.target_id))
            {
                targets.insert(host.target_id.to_string(), excerpt(&host.display_name, 80));
            }
        }
    }
    let assistants = if offset == 0 {
        Some(
            chat::local_agents(core, &snapshot)
                .await
                .unwrap_or_default(),
        )
    } else {
        None
    };
    Ok(Reply::Catalog {
        assistants,
        targets,
        approved,
        chat: grant.all_projects,
        name: name.to_owned(),
        projects: page,
        next,
    })
}

pub(super) async fn read(
    core: &Core,
    grant: &Grant,
    project: &str,
    asking: Option<u64>,
) -> Result<Reply> {
    let snapshot = snapshot(core).await?;
    let selected = projects(&snapshot)
        .find(|p| p.id == project && (p.target.is_none() || grant.can_operate(p)))
        .ok_or(Error::Denied)?;
    let chat = grant.can_operate(&selected);
    Ok(Reply::Project {
        asking: asking == Some(selected.version),
        chat,
        agents: if chat {
            chat::agents(core, &snapshot, project).await?
        } else {
            vec![]
        },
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
        .filter(|p| grant.can_operate(p))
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
