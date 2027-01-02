//! Workflow read model and child admission. All guards run in the transaction
//! that appends the event. Historical replay applies only the pure projection.
use super::{json_error, storage_error, to_i64};
use agent_core::{
    AppendRequest, RepositoryError,
    workflow::{self, Change, Outcome},
};
use agent_domain::WorkflowId;
use agent_protocol::{
    EventEnvelope, StreamType,
    workflow::{Phase, Plan, Status, Workflow},
};
use rusqlite::{Connection, OptionalExtension, params};

fn refuse(reason: &str) -> RepositoryError {
    RepositoryError::Unavailable(reason.into())
}

pub(super) fn load(db: &Connection, id: &str) -> Result<Option<Workflow>, RepositoryError> {
    let row: Option<String> = db
        .query_row("SELECT state_json FROM workflows WHERE id=?1", [id], |r| {
            r.get(0)
        })
        .optional()
        .map_err(storage_error)?;
    row.map(|s| serde_json::from_str(&s).map_err(json_error))
        .transpose()
}

pub(super) fn list(db: &Connection, active_only: bool) -> Result<Vec<Workflow>, RepositoryError> {
    let mut query = db
        .prepare(if active_only {
            "SELECT state_json FROM workflows WHERE active=1 ORDER BY sequence"
        } else {
            "SELECT state_json FROM workflows ORDER BY sequence DESC"
        })
        .map_err(storage_error)?;
    let rows = query
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(storage_error)?;
    rows.map(|row| serde_json::from_str(&row.map_err(storage_error)?).map_err(json_error))
        .collect()
}

fn check_project(db: &Connection, plan: &Plan) -> Result<(), RepositoryError> {
    let valid:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM projects WHERE project_id=?1 AND stream_version=?2 AND target_id IS ?3 AND display_name<>?4)",
        params![plan.project_id.as_str(),to_i64(plan.project_version)?,plan.target_id.as_ref().map(agent_domain::TargetId::as_str),agent_domain::SCRATCH_PROJECT_NAME],|r|r.get(0)).map_err(storage_error)?;
    if !valid {
        return Err(refuse("workflow project binding changed"));
    }
    Ok(())
}

fn reusable(
    db: &Connection,
    plan: &Plan,
    actor: &agent_protocol::ActorRef,
    task: &agent_domain::TaskId,
    node: &str,
) -> Result<bool, RepositoryError> {
    if plan.parent_task_id.as_ref() != Some(task) || actor != &agent_protocol::ActorRef::LocalUser {
        return Ok(false);
    }
    let Some(source) = node.strip_prefix("resume_") else {
        return Ok(false);
    };
    let Some(old) = load(db, source)? else {
        return Ok(false);
    };
    let Some((step, a)) = old.plan.nodes.iter().find_map(|n| {
        old.current(&n.id)
            .filter(|a| &a.task_id == task)
            .map(|a| (n, a))
    }) else {
        return Ok(false);
    };
    if !workflow::can_continue(&old, step, a, plan) {
        return Ok(false);
    }
    check_project(db, plan)?;
    db.query_row("SELECT EXISTS(SELECT 1 FROM workflow_children c WHERE c.task_id=?1 AND c.workflow_id=?2 AND (SELECT max(sequence) FROM events WHERE stream_type='task' AND stream_id=?1 AND event_type='turn.queued')=?3)",params![task.as_str(),source,to_i64(a.binding.as_ref().unwrap().queued_sequence)?],|r|r.get(0)).map_err(storage_error)
}

pub(super) fn admit(db: &Connection, request: &AppendRequest) -> Result<(), RepositoryError> {
    let event = &request.events[0];
    let id = &event.stream.stream_id;
    match event.stream.stream_type {
        StreamType::Workflow => {
            if request.expected_stream_version.is_none() || request.events.len() != 1 {
                return Err(refuse("expected exactly one versioned workflow change"));
            }
            let change: Change =
                serde_json::from_value(event.payload.clone()).map_err(json_error)?;
            match change {
                Change::Started { plan, actor } => {
                    check_project(db, &plan)?;
                    check_memories(db, &plan)?;
                    if let Some(parent) = &plan.parent_task_id {
                        if let [n] = plan.nodes.as_slice()
                            && n.id.starts_with("resume_")
                        {
                            let pending:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM workflows WHERE active=1 AND parent_task=?1 AND json_extract(state_json,'$.plan.nodes[0].id')=?2)",params![parent.as_str(),n.id],|r|r.get(0)).map_err(storage_error)?;
                            if pending || !reusable(db, &plan, &actor, parent, &n.id)? {
                                return Err(refuse("worker no longer available"));
                            }
                        }
                        let exists:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM tasks WHERE task_id=?1 AND project_id=?2)",
                            params![parent.as_str(),plan.project_id.as_str()],|r|r.get(0)).map_err(storage_error)?;
                        if !exists {
                            return Err(refuse("workflow parent unavailable"));
                        }
                    }
                }
                Change::Continued => {
                    let w = load(db, id)?.ok_or_else(|| refuse("missing workflow"))?;
                    check_project(db, &w.plan)?;
                    check_memories(db, &w.plan)?;
                }
                Change::ReviewRequested { .. } => {
                    let w = load(db, id)?.ok_or_else(|| refuse("missing workflow"))?;
                    check_project(db, &w.plan)?;
                }
                Change::Claimed {
                    task_id,
                    node,
                    number,
                    ..
                } => {
                    let occupied: usize = db
                        .query_row(
                            "SELECT COALESCE(SUM(occupied),0) FROM workflows WHERE active=1",
                            [],
                            |r| r.get(0),
                        )
                        .map_err(storage_error)?;
                    if occupied >= usize::from(workflow::scheduler::MAX_PARALLEL) {
                        return Err(refuse("workflow capacity reached"));
                    }
                    let used:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM events WHERE stream_type='task' AND stream_id=?1)",[task_id.as_str()],|r|r.get(0)).map_err(storage_error)?;
                    let w = load(db, id)?.ok_or_else(|| refuse("missing workflow"))?;
                    if used && !(number == 1 && reusable(db, &w.plan, &w.actor, &task_id, &node)?)
                        || !used && w.plan.parent_task_id.as_ref() == Some(&task_id)
                    {
                        return Err(refuse("workflow task identity was already used"));
                    }
                }
                Change::Bound {
                    node,
                    number,
                    binding,
                } => {
                    let w = load(db, id)?.ok_or_else(|| refuse("missing workflow"))?;
                    let a = w
                        .current(&node)
                        .filter(|a| a.number == number)
                        .ok_or_else(|| refuse("stale workflow binding"))?;
                    let accepted:bool=db.query_row(
                        "SELECT EXISTS(SELECT 1 FROM events WHERE sequence=?1 AND stream_type='task' AND stream_id=?2
                          AND event_type='turn.queued' AND json_extract(payload_json,'$.turnId')=?3
                          AND json_extract(payload_json,'$.runId')=?4)",
                        params![to_i64(binding.queued_sequence)?,a.task_id.as_str(),binding.turn_id.as_str(),binding.run_id.as_str()],
                        |r|r.get(0),
                    ).map_err(storage_error)?;
                    if !accepted {
                        return Err(refuse("workflow turn receipt mismatch"));
                    }
                }
                Change::Settled {
                    node,
                    number,
                    source_sequence,
                    outcome,
                } => {
                    let w = load(db, id)?.ok_or_else(|| refuse("missing workflow"))?;
                    let a = w
                        .current(&node)
                        .filter(|a| a.number == number)
                        .ok_or_else(|| refuse("stale attempt"))?;
                    if let Some(b) = &a.binding {
                        let seq =
                            source_sequence.ok_or_else(|| refuse("missing terminal event"))?;
                        let kind:Option<String>=db.query_row("SELECT event_type FROM events WHERE sequence=?1 AND stream_type='task' AND stream_id=?2 AND json_extract(payload_json,'$.turnId')=?3 AND (json_extract(payload_json,'$.runId') IS NULL OR json_extract(payload_json,'$.runId')=?4)",
                            params![to_i64(seq)?,a.task_id.as_str(),b.turn_id.as_str(),b.run_id.as_str()],|r|r.get(0)).optional().map_err(storage_error)?;
                        if !matches!(
                            kind.as_deref(),
                            Some("turn.completed" | "turn.failed" | "turn.connection_lost")
                        ) || (matches!(outcome, Outcome::Succeeded { .. })
                            && kind.as_deref() != Some("turn.completed"))
                        {
                            return Err(refuse("terminal event mismatch"));
                        }
                    } else {
                        // Cancellation may race the interval between a durable queue
                        // receipt and the workflow observing that receipt.
                        let queued:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM events WHERE stream_type='task' AND stream_id=?1 AND event_type='turn.queued' AND sequence>(SELECT min(sequence) FROM events WHERE stream_type='workflow' AND stream_id=?2))",params![a.task_id.as_str(),id],|r|r.get(0)).map_err(storage_error)?;
                        if queued {
                            return Err(refuse("bind accepted turn before settlement"));
                        }
                    }
                    if let Outcome::Succeeded { report } = outcome
                        && !matches!(&request.artifacts[..],[artifact] if artifact.metadata.artifact_id==report.artifact_id && artifact.metadata.payload_sha256==report.sha256 && artifact.metadata.byte_length==report.bytes && artifact.metadata.media_type==workflow::REPORT_TYPE)
                    {
                        return Err(refuse("workflow report mismatch"));
                    }
                }
                _ => {}
            }
        }
        StreamType::Task => {
            if request
                .events
                .iter()
                .any(|e| e.event_type == "task.deleted")
            {
                let protected:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM workflows WHERE active=1 AND (parent_task=?1 OR id IN (SELECT workflow_id FROM workflow_children WHERE task_id=?1)))",[id],|r|r.get(0)).map_err(storage_error)?;
                if protected {
                    return Err(refuse("workflow still references task"));
                }
            }
            for child in request
                .events
                .iter()
                .filter(|e| matches!(e.event_type.as_str(), "task.created" | "turn.queued"))
            {
                let owner = db
                    .query_row(
                        "SELECT workflow_id,node,attempt FROM workflow_children WHERE task_id=?1",
                        [id],
                        |r| {
                            Ok((
                                r.get::<_, String>(0)?,
                                r.get::<_, String>(1)?,
                                r.get::<_, u16>(2)?,
                            ))
                        },
                    )
                    .optional()
                    .map_err(storage_error)?;
                let Some((workflow_id, node, number)) = owner else {
                    continue;
                };
                let w = load(db, &workflow_id)?.ok_or_else(|| refuse("missing workflow"))?;
                if w.finished() {
                    // A continuation may be waiting for capacity before its first claim.
                    let reserved:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM workflows WHERE active=1 AND parent_task=?1 AND json_extract(state_json,'$.plan.nodes[0].id')=?2)",params![id,format!("resume_{workflow_id}")],|r|r.get(0)).map_err(storage_error)?;
                    if reserved {
                        return Err(refuse("workflow continuation pending"));
                    }
                    if request.idempotency_key.starts_with("workflow:") {
                        return Err(refuse("workflow already finished"));
                    }
                    continue;
                }
                let a = w
                    .current(&node)
                    .filter(|a| a.number == number)
                    .ok_or_else(|| refuse("obsolete workflow attempt"))?;
                let (action, expected) = match (&a.phase, child.event_type.as_str()) {
                    (Phase::Claimed, "task.created") => ("create", &a.create_fingerprint),
                    (
                        Phase::Created {
                            submit_fingerprint, ..
                        },
                        "turn.queued",
                    ) => ("submit", submit_fingerprint),
                    _ => return Err(refuse("unexpected workflow child command")),
                };
                if !matches!(w.status, Status::Active | Status::NeedsAttention)
                    || request.idempotency_key != workflow::dispatch_key(&w, &node, number, action)
                    || request.request_fingerprint.as_ref() != Some(expected)
                {
                    return Err(refuse("workflow dispatch superseded"));
                }
                check_project(db, &w.plan)?;
                check_memories(db, &w.plan)?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn project(db: &Connection, event: &EventEnvelope) -> Result<(), RepositoryError> {
    let id = &event.stream.stream_id;
    let change: Change = serde_json::from_value(event.payload.clone()).map_err(json_error)?;
    if change.event_type() != event.event_type {
        return Err(refuse("unexpected workflow event"));
    }
    let state = workflow::apply(
        load(db, id)?,
        WorkflowId::parse(id).map_err(|_| refuse("invalid workflow ID"))?,
        change.clone(),
        event.occurred_at.timestamp_millis(),
    )
    .map_err(|e| refuse(&e.to_string()))?;
    if state.version != event.stream_version {
        return Err(refuse("workflow version mismatch"));
    }
    db.execute("INSERT INTO workflows(id,parent_task,active,occupied,sequence,state_json) VALUES(?1,?2,?3,?4,?5,?6)
        ON CONFLICT(id) DO UPDATE SET active=excluded.active,occupied=excluded.occupied,sequence=excluded.sequence,state_json=excluded.state_json",
        params![id,state.plan.parent_task_id.as_ref().map(agent_domain::TaskId::as_str),!state.finished(),state.occupied(),to_i64(event.sequence)?,serde_json::to_string(&state).map_err(json_error)?]).map_err(storage_error)?;
    if let Change::Claimed {
        task_id,
        node,
        number,
        ..
    } = change
    {
        if state.plan.parent_task_id.as_ref() == Some(&task_id) {
            let source = node
                .strip_prefix("resume_")
                .ok_or_else(|| refuse("invalid source"))?;
            if db.execute("UPDATE workflow_children SET workflow_id=?1,node=?2,attempt=?3 WHERE task_id=?4 AND workflow_id=?5",params![id,node,number,task_id.as_str(),source]).map_err(storage_error)?!=1{return Err(refuse("worker no longer available"));}
            return Ok(());
        }
        db.execute(
            "INSERT INTO workflow_children(task_id,workflow_id,node,attempt) VALUES(?1,?2,?3,?4)",
            params![task_id.as_str(), id, node, number],
        )
        .map_err(storage_error)?;
    }
    Ok(())
}

use agent_domain::ProjectId;
use agent_protocol::workflow::{MemoryEntry, MemoryKind};

/// Memory text is mutable user data. Keep it out of the immutable event
/// history so deleting a note cannot be reversed by a projection rebuild.
pub(super) fn memories(
    db: &Connection,
    project: Option<&ProjectId>,
) -> Result<Vec<MemoryEntry>, RepositoryError> {
    // Old stores are read without schema changes. Metadata appears on first edit.
    let meta = meta_expr(db)?;
    let mut query = db
        .prepare(&format!(
            "SELECT id,project_id,kind,text,version,author,updated_at,{meta} FROM workflow_memory
        WHERE deleted=0 AND (project_id IS NULL OR project_id=?1)
        ORDER BY updated_at DESC,id"
        ))
        .map_err(storage_error)?;
    let rows = query
        .query_map([project.map(ProjectId::as_str)], |row| {
            Ok(MemoryEntry {
                meta: row
                    .get::<_, Option<String>>(7)?
                    .map(|raw| serde_json::from_str(&raw).map_err(super::sql_json_error))
                    .transpose()?
                    .flatten(),
                id: super::parse_id(row.get(0)?)?,
                project_id: row
                    .get::<_, Option<String>>(1)?
                    .map(super::parse_id)
                    .transpose()?,
                kind: serde_json::from_str(&row.get::<_, String>(2)?)
                    .map_err(super::sql_json_error)?,
                text: row.get(3)?,
                version: row.get(4)?,
                author: serde_json::from_str(&row.get::<_, String>(5)?)
                    .map_err(super::sql_json_error)?,
                updated_at: row.get(6)?,
            })
        })
        .map_err(storage_error)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(storage_error)
}

pub(super) fn meta_expr(db: &Connection) -> Result<&'static str, RepositoryError> {
    Ok(if has_meta(db)? {
        "(SELECT metadata FROM workflow_memory_meta WHERE memory_id=workflow_memory.id)"
    } else {
        "NULL"
    })
}
fn has_meta(db: &Connection) -> Result<bool, RepositoryError> {
    db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='workflow_memory_meta')",[],|r|r.get(0)).map_err(storage_error)
}

pub(super) fn edit_memory(
    db: &mut Connection,
    entry: &MemoryEntry,
    delete: bool,
) -> Result<(), RepositoryError> {
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(storage_error)?;
    let project = entry.project_id.as_ref().map(ProjectId::as_str);
    if entry.kind == MemoryKind::Alias && project.is_none() {
        return Err(refuse("alias requires project"));
    }
    if let Some(scope) = project {
        let exists: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM projects WHERE project_id=?1)",
                [scope],
                |r| r.get(0),
            )
            .map_err(storage_error)?;
        if !exists {
            return Err(refuse("memory project unavailable"));
        }
    }
    let kind = serde_json::to_string(&entry.kind).map_err(json_error)?;
    let author = serde_json::to_string(&entry.author).map_err(json_error)?;
    let id = entry.id.as_str();
    let expected = to_i64(entry.version)?;
    let changed=if entry.version==0 && !delete {
        tx.execute("INSERT OR IGNORE INTO workflow_memory(id,project_id,kind,text,version,author,updated_at)
            VALUES(?1,?2,?3,?4,1,?5,?6)",params![id,project,kind,entry.text,author,entry.updated_at])
    }else{
        let meta=meta_expr(&tx)?;
        let owner=entry.meta.as_ref().and_then(|m|m.bot_id.as_deref());
        tx.execute(&format!("UPDATE workflow_memory SET text=?4,version=version+1,author=?5,updated_at=?6,deleted=?7
            WHERE id=?1 AND project_id IS ?2 AND kind=?3 AND version=?8 AND deleted=0 AND json_extract({meta},'$.botId') IS ?9"),
            params![id,project,kind,if delete {""}else{&entry.text},author,entry.updated_at,delete,expected,owner])
    }.map_err(storage_error)?;
    if changed != 1 {
        let actual = tx
            .query_row(
                "SELECT version FROM workflow_memory WHERE id=?1",
                [id],
                |r| r.get(0),
            )
            .optional()
            .map_err(storage_error)?
            .unwrap_or(0);
        return Err(RepositoryError::Conflict {
            expected: entry.version,
            actual,
        });
    }
    tx.execute_batch("CREATE TABLE IF NOT EXISTS workflow_memory_meta(memory_id TEXT PRIMARY KEY,metadata TEXT NOT NULL)").map_err(storage_error)?;
    if delete {
        tx.execute("DELETE FROM workflow_memory_meta WHERE memory_id=?1", [id])
            .map_err(storage_error)?;
    } else {
        tx.execute(
            "INSERT OR REPLACE INTO workflow_memory_meta VALUES(?1,?2)",
            params![id, serde_json::to_string(&entry.meta).map_err(json_error)?],
        )
        .map_err(storage_error)?;
    }
    tx.commit().map_err(storage_error)
}

fn check_memories(db: &Connection, plan: &Plan) -> Result<(), RepositoryError> {
    for reference in &plan.memories {
        let meta = meta_expr(db)?;
        let valid:bool=db.query_row(&format!("SELECT EXISTS(SELECT 1 FROM workflow_memory WHERE id=?1 AND version=?2 AND deleted=0
            AND (project_id IS NULL OR project_id=?3) AND kind=?4 AND json_extract({meta},'$.botId') IS ?5 AND COALESCE(json_extract({meta},'$.expiresAt') > ?6,1))"),
            params![reference.id.as_str(),to_i64(reference.version)?,plan.project_id.as_str(),serde_json::to_string(&MemoryKind::Note).map_err(json_error)?,plan.bot_id,chrono::Utc::now().timestamp_millis()],|r|r.get(0)).map_err(storage_error)?;
        if !valid {
            return Err(refuse("workflow memory changed"));
        }
    }
    Ok(())
}
