//! Managed agent accounts: durable, validated, and kept apart in session maps.
use agent_core::{Core, CoreRepository};
use agent_protocol::{AgentAccount, AgentAccounts, CommandEnvelope, CoreCommand};
use agent_store::SqliteStore;
use std::sync::Arc;

const FIRST: &str = "acc_0123456789abcdef0123456789abcdef";
const SECOND: &str = "acc_fedcba9876543210fedcba9876543210";

fn set(revision: u64, ids: &[&str]) -> CommandEnvelope<CoreCommand> {
    let mut envelope = CommandEnvelope::local(CoreCommand::SetAgentAccounts(AgentAccounts {
        accounts: ids
            .iter()
            .map(|id| AgentAccount {
                account_id: (*id).into(),
                provider_id: "codex".into(),
                label: None,
            })
            .collect(),
    }));
    envelope.expected_stream_version = Some(revision);
    envelope
}

#[tokio::test]
async fn accounts_persist_replay_and_reject_stale_revisions() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("state.db");
    let request = set(0, &[FIRST, SECOND]);
    let ack;
    {
        let store = Arc::new(SqliteStore::open(&path).unwrap());
        let core = Arc::new(Core::new(store.clone()));
        assert_eq!(core.agent_accounts().await.unwrap().revision, 0);
        ack = core.execute(request.clone()).await.unwrap();
        // A lost acknowledgement replays; a stale revision is refused.
        assert_eq!(core.execute(request.clone()).await.unwrap(), ack);
        assert!(core.execute(set(0, &[FIRST])).await.is_err());
        core.execute(set(1, &[FIRST])).await.unwrap();
        store.rebuild_projections().unwrap();
    }
    let reopened = Arc::new(Core::new(Arc::new(SqliteStore::open(&path).unwrap())));
    let snapshot = reopened.agent_accounts().await.unwrap();
    assert_eq!(snapshot.revision, 2);
    assert_eq!(snapshot.accounts.accounts.len(), 1);
    assert_eq!(snapshot.accounts.accounts[0].account_id, FIRST);
    assert_eq!(reopened.execute(request).await.unwrap(), ack);
}

#[tokio::test]
async fn invalid_accounts_never_reach_the_store() {
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core = Arc::new(Core::new(store.clone()));
    assert!(core.execute(set(0, &["acc_../../etc"])).await.is_err());
    assert!(core.execute(set(0, &[FIRST, FIRST])).await.is_err());
    assert_eq!(store.agent_accounts().await.unwrap().revision, 0);
}

#[tokio::test]
async fn each_account_keeps_its_own_session_in_a_conversation() {
    use agent_core::AppendRequest;
    use agent_domain::{CommandId, ExecutorRef, InstallationId, ProjectId, ProviderId, TaskId};
    use agent_protocol::{NewEvent, StreamRef, StreamType};
    use chrono::Utc;
    use serde_json::json;

    let directory = tempfile::tempdir().unwrap();
    let store = Arc::new(SqliteStore::open(directory.path().join("state.db")).unwrap());
    let append = |stream: StreamRef, kind: &str, payload: serde_json::Value| {
        let event = NewEvent::hub(stream, kind, payload);
        let store = store.clone();
        async move {
            store
                .append(AppendRequest {
                    request_fingerprint: None,
                    command_id: CommandId::new(),
                    idempotency_key: event.event_id.to_string(),
                    expected_stream_version: None,
                    artifacts: vec![],
                    events: vec![event],
                })
                .await
                .unwrap();
        }
    };
    let project = ProjectId::new();
    let task = TaskId::new();
    let installation = InstallationId::new().to_string();
    let executors = [None, Some(FIRST), Some(SECOND)].map(|account| ExecutorRef {
        provider_id: ProviderId::parse("codex").unwrap(),
        installation_id: Some(installation.clone()),
        account_id: account.map(str::to_owned),
    });
    let stream = StreamRef {
        stream_type: StreamType::Task,
        stream_id: task.to_string(),
    };
    append(
        StreamRef {
            stream_type: StreamType::Project,
            stream_id: project.to_string(),
        },
        "project.registered",
        json!({"projectId":project,"displayName":"accounts","path":directory.path()}),
    )
    .await;
    append(
        stream.clone(),
        "task.created",
        json!({"taskId":task,"projectId":project,"title":"Accounts","preferredExecutor":executors[0]}),
    )
    .await;
    for (index, executor) in executors.iter().enumerate() {
        append(
            stream.clone(),
            "session.ready",
            json!({
                "taskId":task,"sessionMapId":agent_domain::SessionMapId::new(),
                "executor":executor,"nativeSessionId":format!("native-{index}"),
                "workspaceLocator":directory.path(),"createdAt":Utc::now(),
                "resumeCapability":"supported","status":"active",
            }),
        )
        .await;
    }
    for rebuilt in [false, true] {
        if rebuilt {
            store.rebuild_projections().unwrap();
        }
        let maps = store.bootstrap().await.unwrap().session_maps;
        assert_eq!(maps.len(), 3);
        for (index, executor) in executors.iter().enumerate() {
            let map = maps.iter().find(|map| &map.executor == executor).unwrap();
            assert_eq!(map.native_session_id, format!("native-{index}"));
        }
    }
}
