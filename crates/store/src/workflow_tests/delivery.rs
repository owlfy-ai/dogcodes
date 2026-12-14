use super::*;
use driver_api::{
    AgentDriver, DriverError, DriverEvent, DriverEventStream, PermissionCatalog, PromptRequest,
    SessionHandle, SessionRequest,
};
use serde_json::{Value, json};
use std::{fs, path::Path, process::Command};

fn git(path: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(path)
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@localhost",
            "-c",
            "commit.gpgSign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

const REQUEST: &str = "帮我在钵钵虾中实现会员积分系统，Claude 负责后端，Gemini 负责前端，GPT 负责测试，Kimi 负责审查。你自行协调他们，发现问题就安排返工，直到功能开发完成、测试通过，再通知我验收。";
struct Worker(agent_domain::ExecutorRef);

#[async_trait::async_trait]
impl AgentDriver for Worker {
    fn executor(&self) -> &agent_domain::ExecutorRef {
        &self.0
    }
    fn driver_version(&self) -> &'static str {
        "fixture"
    }
    fn supports_tool_free_session(&self) -> bool {
        self.0.provider_id.as_str() == "fake"
    }
    async fn create_tool_free_session(
        &self,
        _: &str,
        _: Option<&str>,
        system: Option<&str>,
    ) -> Result<SessionHandle, DriverError> {
        assert!(system.unwrap().contains("maxReworks"));
        Ok(SessionHandle::new("bot".into()))
    }
    async fn permission_catalog(&self, _: Option<&str>) -> Result<PermissionCatalog, DriverError> {
        Ok(PermissionCatalog::new(
            "default",
            &[
                ("default", "Default", "supervised", false),
                ("read-only", "Read only", "read only", false),
            ],
        ))
    }
    async fn create_session(&self, r: SessionRequest) -> Result<SessionHandle, DriverError> {
        assert!(r.additional_directories.is_empty());
        Ok(SessionHandle::new(r.working_directory))
    }
    async fn prompt(
        &self,
        h: &SessionHandle,
        r: PromptRequest,
    ) -> Result<DriverEventStream, DriverError> {
        let provider = self.0.provider_id.as_str();
        let text = if provider == "fake" {
            let input: Value = serde_json::from_str(&r.prompt).unwrap();
            assert_eq!(input["user"], REQUEST);
            let key = |id: &str| {
                input["agents"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|a| a["provider"] == id)
                    .unwrap()["key"]
                    .clone()
            };
            json!({"tool":"dispatch","arguments":{"projectKey":input["projects"][0]["key"],"goal":"会员积分系统","delivery":{"maxReworks":2},"nodes":[
                {"id":"api","agent":key("claude-code"),"kind":"implement","instruction":"后端","inputs":[]},
                {"id":"ui","agent":key("antigravity"),"kind":"implement","instruction":"前端","inputs":[]},
                {"id":"tests","agent":key("codex"),"kind":"test","instruction":"验证积分","inputs":["api","ui"]},
                {"id":"audit","agent":key("kimi"),"kind":"review","instruction":"检查实现","inputs":["tests"]}
            ]}}).to_string()
        } else {
            assert_eq!(h.native_session_id, r.working_directory);
            let dir = Path::new(&r.working_directory);
            let head = git(dir, &["rev-parse", "HEAD"]);
            assert!(r.prompt.contains(&head));
            assert!(r.additional_directories.is_empty());
            match provider {
                "kimi" if r.prompt.contains("gate fixture") => {
                    json!({"verdict":"approved","head":"obsolete"}).to_string()
                }
                _ if r.prompt.contains("gate fixture") => {
                    fs::write(dir.join("feature.js"), "module.exports = 1;").unwrap();
                    "done".into()
                }
                _ if r.prompt.contains("parallel fixture") => {
                    fs::write(dir.join("same.txt"), provider).unwrap();
                    "done".into()
                }
                _ if r.prompt.contains("sensitive fixture") => {
                    fs::write(dir.join("package.json"), "{\"scripts\":{}}").unwrap();
                    "done".into()
                }
                "claude-code" => {
                    let first = !dir.join("api.js").exists();
                    if first {
                        assert!(!dir.join("ui.js").exists());
                    } else {
                        assert!(r.prompt.contains("failed"));
                    }
                    fs::write(
                        dir.join("api.js"),
                        if first {
                            "module.exports = 0"
                        } else {
                            "module.exports = 42"
                        },
                    )
                    .unwrap();
                    "后端已完成".into()
                }
                "antigravity" => {
                    let first = !dir.join("ui.js").exists();
                    if first {
                        assert!(!dir.join("api.js").exists());
                    }
                    let corrected = r.prompt.contains("积分单位");
                    fs::write(
                        dir.join("ui.js"),
                        if corrected {
                            "module.exports = '积分'"
                        } else {
                            "module.exports = '分'"
                        },
                    )
                    .unwrap();
                    "前端已完成".into()
                }
                "codex" => {
                    assert!(dir.join("api.js").exists() && dir.join("ui.js").exists());
                    fs::write(
                        dir.join("points.test.js"),
                        "require('node:assert').strictEqual(require('./api'), 42)",
                    )
                    .unwrap();
                    "测试通过".into()
                }
                "kimi" => {
                    assert!(r.prompt.contains("\"exit\":0"));
                    assert!(
                        fs::read_to_string(dir.join("api.js"))
                            .unwrap()
                            .contains("42")
                    );
                    if fs::read_to_string(dir.join("ui.js")).unwrap().contains("积分"){
                        json!({"verdict":"approved","head":head})
                    }else{
                        json!({"verdict":"changes_requested","head":head,"owners":["ui"],"findings":"积分单位显示错误"})
                    }.to_string()
                }
                _ => unreachable!(),
            }
        };
        Ok(Box::pin(futures::stream::iter(vec![
            Ok(DriverEvent::TurnStarted {
                native_turn_id: None,
            }),
            Ok(DriverEvent::TextDelta {
                item_id: "answer".into(),
                text,
            }),
            Ok(DriverEvent::TurnCompleted {
                summary: "ok".into(),
            }),
        ])))
    }
    async fn interrupt(&self, _: &SessionHandle) -> Result<(), DriverError> {
        Ok(())
    }
    async fn shutdown(&self, _: SessionHandle) -> Result<(), DriverError> {
        Ok(())
    }
}

#[tokio::test]
async fn points_delivery_requires_real_green_tests_and_current_review() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("shop");
    fs::create_dir(&dir).unwrap();
    git(&dir, &["init"]);
    fs::write(dir.join("package.json"), "{}").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-m", "base"]);
    let base = git(&dir, &["rev-parse", "HEAD"]);
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core =
        Arc::new(Core::new(store.clone()).with_conversation_drafts(temp.path().join("scratch")));
    for id in ["fake", "claude-code", "antigravity", "codex", "kimi"] {
        register(&core, store.as_ref(), Arc::new(Worker(executor(id)))).await;
    }
    test_plan(&core, dir.to_str().unwrap()).await;
    bot(&core,json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":0,"text":REQUEST})).await.unwrap();
    let inbox = wait_bot(&core).await;
    let response = &inbox["items"][0]["data"]["response"];
    let plan: Plan = serde_json::from_value(response["dispatch"]["plan"].clone())
        .unwrap_or_else(|e| panic!("{e} {response}"));
    assert!(core.workflows(false).await.unwrap().is_empty());
    let id = WorkflowId::new();
    core.start_workflow(&id, ActorRef::LocalUser, plan)
        .await
        .unwrap();
    let (w, parallel) = wait_delivery(&core, &id).await;
    assert_eq!(w.status, Status::Completed, "{w:?}");
    store.rebuild_projections().unwrap();
    assert_eq!(core.workflow(&id).await.unwrap(), w);
    let d = w.delivery.as_ref().unwrap();
    assert!(d.ready && parallel);
    assert_eq!(d.round, 3);
    assert_eq!(
        d.checks.iter().map(|v| v.exit).collect::<Vec<_>>(),
        [Some(1), Some(0), Some(0)]
    );
    assert_eq!(w.attempts["api"].len(), 2);
    assert_eq!(w.attempts["ui"].len(), 3);
    assert_eq!(w.attempts["tests"].len(), 3);
    assert_eq!(w.attempts["audit"].len(), 2);
    let candidate = Path::new(&d.directory).join(format!("integration-{}", d.head));
    assert_eq!(git(&candidate, &["rev-parse", "HEAD"]), d.head);
    assert!(
        fs::read_to_string(candidate.join("ui.js"))
            .unwrap()
            .contains("积分")
    );
    assert_eq!(git(&dir, &["status", "--porcelain"]), "");
    let diff = core
        .workflow_call(
            ActorRef::LocalUser,
            WorkflowCall::DeliveryDiff {
                id: id.clone(),
                head: d.head.clone(),
            },
        )
        .await
        .unwrap();
    assert!(diff.as_str().unwrap().contains("api.js") && diff.as_str().unwrap().contains("ui.js"));
    assert!(
        core.workflow_call(
            ActorRef::LocalUser,
            WorkflowCall::DeliveryDiff {
                id: id.clone(),
                head: "HEAD".into()
            }
        )
        .await
        .is_err()
    );
    let inbox = wait_bot(&core).await;
    assert_eq!(
        inbox["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["event"] == "workflow.ready")
            .count(),
        1
    );
    assert_eq!(git(&dir, &["rev-parse", "HEAD"]), base);
    assert!(!dir.join("api.js").exists());
    let adopt = || WorkflowCall::AdoptDelivery {
        id: id.clone(),
        version: w.version,
        head: d.head.clone(),
    };
    fs::write(dir.join("local.txt"), "local").unwrap();
    assert!(
        core.workflow_call(ActorRef::LocalUser, adopt())
            .await
            .is_err()
    );
    assert!(!dir.join("api.js").exists());
    fs::remove_file(dir.join("local.txt")).unwrap();
    let adopted = core
        .workflow_call(ActorRef::LocalUser, adopt())
        .await
        .unwrap();
    assert_eq!(adopted["delivery"]["adopted"], d.head);
    assert_eq!(git(&dir, &["rev-parse", "HEAD"]), base);
    assert_eq!(git(&dir, &["diff", "--cached", "--name-only"]), "");
    assert_eq!(
        fs::read(dir.join("api.js")).unwrap(),
        fs::read(candidate.join("api.js")).unwrap()
    );
    store.rebuild_projections().unwrap();
    assert_eq!(
        core.workflow_call(ActorRef::LocalUser, adopt())
            .await
            .unwrap(),
        adopted
    );
}

#[tokio::test]
async fn candidates_stay_separate_and_conflicts_or_control_files_cannot_pass() {
    use agent_protocol::workflow::{Check, DeliveryPolicy};
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("source");
    fs::create_dir(&dir).unwrap();
    git(&dir, &["init"]);
    fs::write(dir.join("package.json"), "{}").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-m", "base"]);
    let base = git(&dir, &["rev-parse", "HEAD"]);
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core =
        Arc::new(Core::new(store.clone()).with_conversation_drafts(tmp.path().join("scratch")));
    let mut plan = test_plan(&core, dir.to_str().unwrap()).await;
    plan.goal = "parallel fixture".into();
    plan.nodes.truncate(2);
    plan.deliverable = "b".into();
    plan.additional_deliverables = vec!["a".into()];
    for (node, provider) in plan.nodes.iter_mut().zip(["claude-code", "antigravity"]) {
        let agent = executor(provider);
        register(&core, store.as_ref(), Arc::new(Worker(agent.clone()))).await;
        node.executor = agent;
        node.access = Access::Write;
        node.kind = NodeKind::Implement;
        node.permission_mode = "default".into();
    }
    plan.delivery = Some(DeliveryPolicy {
        base: base.clone(),
        candidates: true,
        max_reworks: 0,
        checks: vec![],
    });
    let id = WorkflowId::new();
    fs::write(dir.join("dirty"), "local edits").unwrap();
    assert!(
        core.start_workflow(&id, ActorRef::LocalUser, plan.clone())
            .await
            .is_err()
    );
    assert!(core.workflows(false).await.unwrap().is_empty());
    fs::remove_file(dir.join("dirty")).unwrap();
    core.start_workflow(&id, ActorRef::LocalUser, plan.clone())
        .await
        .unwrap();
    let w = finish(&core, &id).await;
    let d = w.delivery.unwrap();
    assert!(d.ready);
    assert_eq!(d.head, base);
    assert_eq!(d.revisions.len(), 2);
    assert_ne!(d.revisions[0].source, d.revisions[1].source);
    assert!(
        d.revisions
            .iter()
            .all(|r| r.base == base && r.source == r.result)
    );
    plan.delivery = Some(DeliveryPolicy {
        base: base.clone(),
        candidates: false,
        max_reworks: 0,
        checks: vec![Check::Node],
    });
    for (goal, reason) in [
        ("parallel fixture", "merge_conflict"),
        ("sensitive fixture", "sensitive_changes"),
    ] {
        plan.goal = goal.into();
        let id = WorkflowId::new();
        core.start_workflow(&id, ActorRef::LocalUser, plan.clone())
            .await
            .unwrap();
        let w = finish(&core, &id).await;
        assert_eq!(w.status, Status::NeedsAttention);
        let d = w.delivery.unwrap();
        assert_eq!(d.issue.as_deref(), Some(reason));
        assert!(!d.ready && d.checks.is_empty());
        assert_eq!(git(&dir, &["rev-parse", "HEAD"]), base);
        assert_eq!(git(&dir, &["status", "--porcelain"]), "");
    }
}

async fn wait_delivery(core: &Arc<Core>, id: &WorkflowId) -> (Workflow, bool) {
    let mut parallel = false;
    let w = tokio::time::timeout(std::time::Duration::from_mins(4), async {
        loop {
            core.reconcile_workflows().await.unwrap();
            let w = core.workflow(id).await.unwrap();
            parallel |= w.occupied() >= 2;
            if w.finished() || (w.status == Status::NeedsAttention && w.occupied() == 0) {
                break w;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    (w, parallel)
}

#[tokio::test]
async fn passing_claims_empty_tests_stale_reviews_and_exhaustion_never_notify_ready() {
    use agent_protocol::workflow::{Check, DeliveryPolicy};
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("source");
    fs::create_dir(&dir).unwrap();
    git(&dir, &["init"]);
    fs::write(dir.join("package.json"), "{}").unwrap();
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core =
        Arc::new(Core::new(store.clone()).with_conversation_drafts(tmp.path().join("scratch")));
    let mut plan = test_plan(&core, dir.to_str().unwrap()).await;
    plan.goal = "gate fixture".into();
    plan.nodes.truncate(2);
    plan.deliverable = "b".into();
    for (node, provider) in plan.nodes.iter_mut().zip(["claude-code", "kimi"]) {
        node.executor = executor(provider);
        register(
            &core,
            store.as_ref(),
            Arc::new(Worker(node.executor.clone())),
        )
        .await;
    }
    plan.nodes[0].access = Access::Write;
    plan.nodes[0].kind = NodeKind::Implement;
    plan.nodes[0].permission_mode = "default".into();
    plan.nodes[1].kind = NodeKind::Review;
    plan.nodes[1].inputs = vec!["a".into()];
    for (test, issue, rounds) in [
        (None, "missing_test_evidence", 1),
        (Some("throw Error('failed')"), "rework_limit", 2),
        (
            Some("require('node:assert').equal(require('./feature'),1)"),
            "review_unverified",
            1,
        ),
    ] {
        if let Some(test) = test {
            fs::write(dir.join("gate.test.js"), test).unwrap();
        }
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-m", "test version"]);
        plan.delivery = Some(DeliveryPolicy {
            base: git(&dir, &["rev-parse", "HEAD"]),
            candidates: false,
            max_reworks: 1,
            checks: vec![Check::Node],
        });
        let id = WorkflowId::new();
        core.start_workflow(&id, ActorRef::LocalUser, plan.clone())
            .await
            .unwrap();
        let (w, _) = wait_delivery(&core, &id).await;
        let d = w.delivery.as_ref().unwrap();
        assert_eq!(w.status, Status::NeedsAttention, "{w:?}");
        assert_eq!(d.issue.as_deref(), Some(issue), "{w:?}");
        assert_eq!(d.round, rounds);
        assert_eq!(w.attempts["a"].len(), usize::from(rounds));
        assert_eq!(w.current("b").is_some(), issue == "review_unverified");
        assert!(!d.ready && !dir.join("feature.js").exists());
        store.rebuild_projections().unwrap();
        assert_eq!(core.workflow(&id).await.unwrap(), w);
    }
    let inbox = wait_bot(&core).await;
    assert!(
        !inbox["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["event"] == "workflow.ready")
    );
}
