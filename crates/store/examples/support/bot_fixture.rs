use agent_core::{
    Core,
    workflow::{BotCall, WorkflowCall},
};
use agent_domain::{CommandId, ProjectId};
use agent_protocol::{
    ActorRef, CommandEnvelope, CoreCommand,
    workflow::{Attempt, Node, NodeKind},
};
use serde_json::Value;
use std::{path::Path, sync::Arc, time::Duration};
type Error = Box<dyn std::error::Error>;
pub async fn bot(core: &Arc<Core>, request: BotCall) -> Result<Value, Error> {
    Ok(core
        .workflow_call(ActorRef::LocalUser, WorkflowCall::Bot { request })
        .await?)
}
pub async fn propose(
    core: &Arc<Core>,
    project_id: Option<ProjectId>,
    goal: &str,
    output: &Path,
) -> Result<Value, Error> {
    let request_id = CommandId::new();
    bot(
        core,
        BotCall::Send {
            request_id: request_id.clone(),
            version: 1,
            project_id,
            workflow_id: None,
            text: goal.into(),
            supplement_to: None,
            independent: false,
            attachments: vec![],
        },
    )
    .await?;
    let reply = tokio::time::timeout(Duration::from_mins(6), async {
        loop {
            let inbox = bot(
                core,
                BotCall::Inbox {
                    before: None,
                    after: None,
                },
            )
            .await?;
            if inbox["pending"] == false {
                let item = inbox["items"]
                    .as_array()
                    .and_then(|items| {
                        items.iter().find(|item| {
                            item["data"]["requestId"] == request_id.as_str()
                                && !item["data"]["response"].is_null()
                        })
                    })
                    .ok_or("no matching bot reply")?;
                break Ok::<_, Error>(item["data"]["response"].clone());
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    })
    .await??;
    std::fs::write(output, serde_json::to_vec_pretty(&reply)?)?;
    println!("tool trace {} error {}", reply["tools"], reply["error"]);
    Ok(reply)
}
fn is_scoped_edit(
    approval: &agent_protocol::PendingApproval,
    provider: &str,
    kind: NodeKind,
    tracked: &[&str; 2],
) -> bool {
    // Simulate the user's one-file consent. No shell, move, new files,
    // session grants, ambiguous summaries or broad write approvals.
    let summary: Value = serde_json::from_str(&approval.command_summary).unwrap_or_default();
    let input = summary.get("input").unwrap_or(&summary);
    let allowed_path = match kind {
        NodeKind::Implement => Some(tracked[0]),
        NodeKind::Test => Some(tracked[1]),
        _ => None,
    };
    allowed_path.is_some_and(|path| match (provider, approval.tool_name.as_str()) {
        ("claude-code", "Edit") => {
            input["file_path"] == path
                && input["new_string"].is_string()
                && input["old_string"].is_string()
        }
        ("codex", "fileChange") => {
            input["scope"] == "reported_files"
                && input["detailsSource"] == "matching_item_started"
                && input["grantRoot"].is_null()
                && input["files"].as_array().is_some_and(|files| {
                    files.len() == 1
                        && files[0]["path"]["path"] == path
                        && files[0]["path"]["relativeTo"] == "current_working_directory"
                        && files[0]["kind"]["type"] == "update"
                        && files[0]["kind"]["movePath"].is_null()
                        && files[0]["diff"].is_string()
                })
        }
        _ => false,
    })
}

pub async fn approve_edits(
    core: &Arc<Core>,
    step: &Node,
    attempt: &Attempt,
    tracked: &[&str; 2],
) -> Result<bool, Error> {
    for approval in core.pending_approvals(&attempt.task_id, 1).await? {
        let allowed = is_scoped_edit(
            &approval,
            step.executor.provider_id.as_str(),
            step.kind,
            tracked,
        );
        let option = approval
            .options
            .iter()
            .find(|o| o.semantic_role == "approve_once");
        println!("native approval {} allowed={allowed}", approval.tool_name);
        let Some(option) = option.filter(|_| allowed) else {
            return Ok(false);
        };
        let mut command = CommandEnvelope::local(CoreCommand::RespondToApproval(
            agent_protocol::RespondToApproval {
                task_id: attempt.task_id.clone(),
                turn_id: approval.turn_id,
                approval_id: approval.approval_id,
                requested_at_sequence: approval.requested_at_sequence,
                option_id: option.option_id.clone(),
                answer: None,
            },
        ));
        command.expected_stream_version = core
            .bootstrap()
            .await?
            .tasks
            .iter()
            .find(|task| task.task_id == attempt.task_id)
            .map(|task| task.stream_version);
        core.execute(command).await?;
    }
    Ok(true)
}
