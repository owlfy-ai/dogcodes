use super::*;
use agent_core::workflow::WorkflowCall;
use agent_protocol::RespondToApproval;
use driver_api::{
    AgentDriver, DriverError, DriverEvent, DriverEventStream, PermissionCatalog, PromptRequest,
    SessionHandle, SessionRequest,
};
use futures::StreamExt;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Interactive(agent_domain::ExecutorRef, AtomicUsize, &'static str);
#[async_trait::async_trait]
impl AgentDriver for Interactive {
    fn executor(&self) -> &agent_domain::ExecutorRef {
        &self.0
    }
    fn driver_version(&self) -> &'static str {
        "fixture"
    }
    async fn permission_catalog(&self, _: Option<&str>) -> Result<PermissionCatalog, DriverError> {
        Ok(PermissionCatalog::new(
            "read-only",
            &[("read-only", "Read only", "test", false)],
        ))
    }
    async fn create_session(&self, r: SessionRequest) -> Result<SessionHandle, DriverError> {
        Ok(SessionHandle::new(r.working_directory))
    }
    async fn prompt(
        &self,
        _: &SessionHandle,
        _: PromptRequest,
    ) -> Result<DriverEventStream, DriverError> {
        let form = agent_domain::QuestionForm {
            title: "label".into(),
            schema: json!({"type":"object","required":["id"],"properties":{"id":{"type":"string"}}}),
        };
        let events = [
            Ok(DriverEvent::TurnStarted {
                native_turn_id: None,
            }),
            Ok(DriverEvent::QuestionRequested {
                native_request_id: "shared".into(),
                form,
            }),
        ];
        Ok(Box::pin(
            futures::stream::iter(events).chain(futures::stream::pending()),
        ))
    }
    async fn respond_to_question(
        &self,
        _: &SessionHandle,
        id: &str,
        a: agent_domain::QuestionAnswer,
    ) -> Result<(), DriverError> {
        assert_eq!(id, "shared");
        assert_eq!(a.values["id"], "private-value");
        self.1.fetch_add(1, Ordering::SeqCst);
        match self.2 {
            "unknown" => futures::future::pending().await,
            "failed" => Err(DriverError::Disconnected("offline".into())),
            _ => Ok(()),
        }
    }
    async fn interrupt(&self, _: &SessionHandle) -> Result<(), DriverError> {
        Ok(())
    }
    async fn shutdown(&self, _: SessionHandle) -> Result<(), DriverError> {
        Ok(())
    }
}

async fn rows(core: &Arc<Core>, id: &WorkflowId) -> Value {
    let value = core
        .workflow_call(
            ActorRef::LocalUser,
            WorkflowCall::WorkerQuestions { id: id.clone() },
        )
        .await
        .unwrap();
    assert!(!value.to_string().contains("private-value"));
    value
}

#[tokio::test]
async fn worker_questions_recover_only_before_claim_and_never_after_stop() {
    for expected in ["sent", "expired", "failed", "unknown"] {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("worker.db");
        let store = Arc::new(SqliteStore::open(&path).unwrap());
        let core = Arc::new(Core::new(store.clone()));
        let driver = Arc::new(Interactive(executor("fake"), AtomicUsize::new(0), expected));
        register(&core, store.as_ref(), driver.clone()).await;
        let mut plan = test_plan(&core, "/tmp/workflow-fixture").await;
        plan.nodes.truncate(1);
        plan.deliverable = "a".into();
        let id = WorkflowId::new();
        core.start_workflow(&id, ActorRef::LocalUser, plan)
            .await
            .unwrap();
        let q = tokio::time::timeout(std::time::Duration::from_secs(8), async {
            loop {
                core.reconcile_workflows().await.unwrap();
                let v = rows(&core, &id).await;
                if v[0]["state"] == "pending" {
                    break v[0].clone();
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        let response:RespondToApproval=serde_json::from_value(json!({"taskId":q["taskId"],"turnId":q["turnId"],"approvalId":q["approvalId"],
            "requestedAtSequence":q["requestedAtSequence"],"optionId":"","answer":{"values":{"id":"private-value"}}})).unwrap();
        let submit = |attempt| {
            core.workflow_call(
                ActorRef::LocalUser,
                WorkflowCall::AnswerWorker {
                    id: id.clone(),
                    node: "a".into(),
                    attempt,
                    response: response.clone(),
                },
            )
        };
        let mut stale = response.clone();
        stale.requested_at_sequence -= 1;
        assert!(
            core.workflow_call(
                ActorRef::LocalUser,
                WorkflowCall::AnswerWorker {
                    id: id.clone(),
                    node: "a".into(),
                    attempt: 1,
                    response: stale
                }
            )
            .await
            .is_err()
        );
        assert!(submit(2).await.is_err());
        submit(1).await.unwrap();
        assert!(submit(1).await.is_err());
        assert_eq!(rows(&core, &id).await[0]["state"], "queued");
        // A second process can recover the intent, but cannot target a run it doesn't own.
        let restarted = Arc::new(Core::new(Arc::new(SqliteStore::open(&path).unwrap())));
        assert_eq!(rows(&restarted, &id).await[0]["state"], "queued");
        assert_eq!(driver.1.load(Ordering::SeqCst), 0);
        if expected == "expired" {
            let w = core.workflow(&id).await.unwrap();
            core.control_workflow(&id, w.version, Control::Cancel)
                .await
                .unwrap();
            core.reconcile_workflows().await.unwrap();
            assert_eq!(rows(&core, &id).await[0]["state"], "expired");
            assert!(submit(1).await.is_err());
            assert_eq!(driver.1.load(Ordering::SeqCst), 0);
        } else {
            let (a, b) = tokio::join!(core.reconcile_workflows(), core.reconcile_workflows());
            a.unwrap();
            b.unwrap();
            tokio::time::timeout(std::time::Duration::from_secs(4), async {
                while rows(&core, &id).await[0]["state"] != expected
                    || driver.1.load(Ordering::SeqCst) == 0
                {
                    tokio::task::yield_now().await
                }
            })
            .await
            .unwrap();
            core.reconcile_workflows().await.unwrap();
            assert_eq!(rows(&restarted, &id).await[0]["state"], expected);
            assert_eq!(driver.1.load(Ordering::SeqCst), 1);
        }
    }
}
