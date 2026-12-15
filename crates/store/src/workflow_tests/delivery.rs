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
            if let Some(kind) = input["signal"]["kind"].as_str() {
                match kind {
                    "triggered"=>{
                        assert!(input["verifiedProjects"][0]["summary"].as_str().unwrap().contains("points.test.js"));
                        json!({"action":"proceed","summary":"已核对关联项目的验收证据"})
                    }
                    "question"=>{
                        assert_eq!(input["signal"]["text"],"接口使用哪个字段？");
                        json!({"action":"proceed","summary":"确认积分接口","messages":{"ui":"使用 balance","tests":"覆盖 balance 字段"}})
                    }
                    "reports" if input["revision"]==1=>json!({"action":"proceed","summary":"补充分录","edits":[{"id":"ledger","template":"api","before":"tests","inputs":["api"],"instruction":"增加积分流水"}]}),
                    "reports"=>json!({"action":"proceed","summary":"继续执行"}),
                    "repair" if input["signal"]["review"]==true=>json!({"action":"repair","owners":["ui"],"summary":"修复积分单位"}),
                    "repair"=>json!({"action":"repair","owners":["api"],"summary":"修正计算"}),
                    "acceptance"=>json!({"action":"accept","summary":"积分功能通过","evidence":[{"label":"积分余额","evidence":"points.test.js 验证积分为 42"},{"label":"余额接口","evidence":"DC02 返回余额"},{"label":"保留用户ID","evidence":"DC03 用户 ID 不变"}]}),
                    _=>panic!("unexpected coordinator signal {input}"),
                }.to_string()
            } else if input["user"] == format!("{REQUEST} 使用当前工作区。")
                && input["toolResults"][0].is_null()
            {
                json!({"tool":"inspect_project","arguments":{"projectKey":input["projects"][0]["key"],"paths":["member.js","新增.tsx"]}}).to_string()
            } else {
                if input["user"] != REQUEST {
                    let profile = &input["toolResults"][0]["result"];
                    assert_eq!(profile["dirty"], true);
                    assert_eq!(profile["snippets"]["新增.tsx"], "local draft");
                    assert_eq!(
                        profile["snippets"]["member.js"],
                        "module.exports=id=>id // current"
                    );
                }
                let key = |id: &str| {
                    input["agents"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|a| a["provider"] == id)
                        .unwrap()["key"]
                        .clone()
                };
                let mut dispatch = json!({"tool":"dispatch","arguments":{"projectKey":input["projects"][0]["key"],"goal":"会员积分系统","delivery":{"maxReworks":2,"criteria":[{"label":"积分余额","kind":"behavior"},{"label":"余额接口","kind":"contract"},{"label":"保留用户ID","kind":"regression"}]},"nodes":[
                    {"id":"api","agent":key("claude-code"),"kind":"implement","instruction":"后端","inputs":[]},
                    {"id":"ui","agent":key("antigravity"),"kind":"implement","instruction":"前端","inputs":[]},
                    {"id":"tests","agent":key("codex"),"kind":"test","instruction":"验证积分","inputs":["api","ui"]},
                    {"id":"audit","agent":key("kimi"),"kind":"review","instruction":"检查实现","inputs":["tests"]}
                ]}});
                if input["projects"].as_array().unwrap().len() == 2 {
                    let sibling = json!({"projectKey":input["projects"][1]["key"],"goal":"积分服务","nodes":dispatch["arguments"]["nodes"],"criteria":dispatch["arguments"]["delivery"]["criteria"]});
                    dispatch["arguments"]["delivery"]["companions"] = json!([sibling]);
                }
                dispatch.to_string()
            }
        } else {
            assert_eq!(h.native_session_id, r.working_directory);
            let dir = Path::new(&r.working_directory);
            let head = git(dir, &["rev-parse", "HEAD"]);
            assert!(r.prompt.contains(&head));
            assert!(r.additional_directories.is_empty());
            match provider {
                "claude-code" if r.prompt.contains("\"node\":\"ledger\"") => {
                    assert!(dir.join("api.js").exists());
                    fs::write(dir.join("ledger.js"), "module.exports = []").unwrap();
                    "流水已完成".into()
                }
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
                    fs::write(dir.join("handler.js"), "module.exports=req=>Response.json({balance:require('./api'),member:new URL(req.url).searchParams.get('id')})").unwrap();
                    "后端已完成".into()
                }
                "antigravity" => {
                    let first = !dir.join("ui.js").exists();
                    if first {
                        assert!(!dir.join("api.js").exists());
                        fs::write(
                            dir.join(".dogcodes-ask-1.json"),
                            r#"{"text":"接口使用哪个字段？"}"#,
                        )
                        .unwrap();
                        tokio::time::timeout(std::time::Duration::from_secs(20), async {
                            loop {
                                if fs::read_dir(dir).unwrap().flatten().any(|entry| {
                                    entry
                                        .file_name()
                                        .to_string_lossy()
                                        .starts_with(".dogcodes-mail-")
                                        && fs::read_to_string(entry.path())
                                            .unwrap()
                                            .contains("使用 balance")
                                }) {
                                    break;
                                }
                                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                            }
                        })
                        .await
                        .unwrap();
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
                    assert!(dir.join("ledger.js").exists());
                    assert!(r.prompt.contains("覆盖 balance 字段"));
                    fs::write(
                        dir.join("points.test.js"),
                        r"const test=require('node:test'),assert=require('node:assert/strict');
                        test('DC01 balance',()=>assert.equal(require('./api'),42));
                        test('DC02 contract',async()=> {
                            const res=require('./handler')(new Request('https://example.invalid/?id=100'));
                            assert.equal(res.status,200);
                            assert.deepEqual(await res.json(),{balance:42,member:'100'});
                        });
                        test('DC03 member id',()=>assert.equal(require('./member')('007'),'007'))",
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
    points(false, false).await;
}
#[tokio::test]
async fn points_workflow_snapshot_preserves_drafts_and_applies_only_agent_changes() {
    points(false, true).await;
}
#[tokio::test]
async fn points_group_waits_for_verified_import_and_replays() {
    points(true, false).await;
}
async fn points(group: bool, dirty: bool) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("shop");
    fs::create_dir(&dir).unwrap();
    git(&dir, &["init"]);
    fs::write(dir.join("member.js"), "module.exports=id=>id").unwrap();
    fs::write(dir.join("package.json"), "{}").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-m", "base"]);
    let base = git(&dir, &["rev-parse", "HEAD"]);
    if dirty {
        fs::write(dir.join("member.js"), "module.exports=id=>id // staged").unwrap();
        git(&dir, &["add", "member.js"]);
        fs::write(dir.join("member.js"), "module.exports=id=>id // current").unwrap();
        fs::write(dir.join("新增.tsx"), "local draft").unwrap();
    }
    let original = git(&dir, &["status", "--porcelain"]);
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core =
        Arc::new(Core::new(store.clone()).with_conversation_drafts(temp.path().join("scratch")));
    for id in ["fake", "claude-code", "antigravity", "codex", "kimi"] {
        register(&core, store.as_ref(), Arc::new(Worker(executor(id)))).await;
    }
    let first = test_plan(&core, dir.to_str().unwrap()).await;
    if group {
        let second = temp.path().join("service");
        git(temp.path(), &["clone", "shop", "service"]);
        test_plan(&core, second.to_str().unwrap()).await;
    }
    let text = if dirty {
        format!("{REQUEST} 使用当前工作区。")
    } else {
        REQUEST.into()
    };
    bot(
        &core,
        json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":0,"text":text}),
    )
    .await
    .unwrap();
    let inbox = wait_bot(&core).await;
    let response = &inbox["items"][0]["data"]["response"];
    let plan: Plan = serde_json::from_value(response["dispatch"]["plan"].clone())
        .unwrap_or_else(|e| panic!("{e} {response}"));
    assert!(core.workflows(false).await.unwrap().is_empty());
    let id: WorkflowId = serde_json::from_value(response["dispatch"]["id"].clone()).unwrap();
    let dir = if plan.project_id == first.project_id {
        dir
    } else {
        temp.path().join("service")
    };
    assert_eq!(
        plan.supervision.as_ref().unwrap().companions.len(),
        usize::from(group)
    );
    if dirty {
        let policy = plan.delivery.as_ref().unwrap();
        assert_eq!(policy.source_head.as_ref(), Some(&base));
        assert_ne!(policy.base, base);
        fs::write(dir.join("新增.tsx"), "changed after preview").unwrap();
        assert!(
            core.start_workflow(&id, ActorRef::LocalUser, plan.clone())
                .await
                .is_err()
        );
        fs::write(dir.join("新增.tsx"), "local draft").unwrap();
    }
    core.start_workflow(&id, ActorRef::LocalUser, plan)
        .await
        .unwrap();
    let (w, parallel) = wait_delivery(&core, &id).await;
    assert_eq!(w.status, Status::Completed, "{w:?}");
    store.rebuild_projections().unwrap();
    assert_eq!(core.workflow(&id).await.unwrap(), w);
    let d = w.delivery.as_ref().unwrap();
    assert!(d.ready && parallel);
    assert_eq!(d.checks.first().unwrap().round, 0);
    assert_eq!(d.checks[4].cases, "DC01 DC02 DC03");
    assert_eq!(d.round, 3);
    assert_eq!(
        d.checks
            .iter()
            .filter(|v| v.round > 0)
            .map(|v| v.exit)
            .collect::<Vec<_>>(),
        [Some(1), Some(0), Some(0), Some(0), Some(0)]
    );
    assert_eq!(w.attempts["api"].len(), 2);
    assert_eq!(w.attempts["ui"].len(), 2);
    assert_eq!(w.attempts["ledger"].len(), 2);
    assert_eq!(w.plan.revision, 2);
    let desk = w.desk.as_ref().unwrap();
    if group {
        let child = core.workflow(&desk.imports[0].id).await.unwrap();
        assert_eq!(child.status, Status::Completed);
        assert_eq!(desk.imports[0].head, child.delivery.unwrap().head);
        assert!(desk.triggered);
        assert!(desk.history[0].at >= child.updated_at);
        assert_eq!(
            git(&temp.path().join("service"), &["status", "--porcelain"]),
            ""
        );
    }
    assert_eq!(desk.approved.as_ref(), Some(&d.head));
    assert_eq!(desk.history.len(), usize::from(desk.turns));
    assert!(
        desk.history
            .iter()
            .any(|r| r.decision.summary == "确认积分接口")
    );
    assert!(
        d.revisions
            .iter()
            .all(|r| r.files.iter().all(|f| !f.starts_with(".dogcodes-")))
    );
    assert_eq!(w.attempts["tests"].len(), 3);
    assert_eq!(w.attempts["audit"].len(), 2);
    let candidate = Path::new(&d.directory).join(format!("integration-{}", d.head));
    assert_eq!(git(&candidate, &["rev-parse", "HEAD"]), d.head);
    assert!(
        fs::read_to_string(candidate.join("ui.js"))
            .unwrap()
            .contains("积分")
    );
    assert_eq!(git(&dir, &["status", "--porcelain"]), original);
    if dirty {
        assert_eq!(
            fs::read_to_string(candidate.join("新增.tsx")).unwrap(),
            "local draft"
        );
        assert_eq!(
            fs::read_to_string(candidate.join("member.js")).unwrap(),
            "module.exports=id=>id // current"
        );
    }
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
    assert!(!diff.as_str().unwrap().contains("local draft"));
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
            .filter(|item| item["event"] == "workflow.ready"
                && item["data"]["workflowId"] == id.to_string())
            .count(),
        1
    );
    assert_eq!(git(&dir, &["rev-parse", "HEAD"]), base);
    assert!(!dir.join("api.js").exists());
    let mut version = w.version;
    if dirty {
        git(temp.path(), &["init", "--bare", "private.git"]);
        let remote = temp.path().join("private.git").canonicalize().unwrap();
        let origin = remote.to_str().unwrap();
        git(&dir, &["remote", "add", "origin", origin]);
        assert!(
            core.publish_candidate(&id, version, &d.head, origin, false)
                .await
                .is_err()
        );
        assert!(git(&remote, &["for-each-ref"]).is_empty());
    } else if !group {
        git(temp.path(), &["init", "--bare", "export.git"]);
        let remote = temp.path().join("export.git").canonicalize().unwrap();
        let origin = remote.to_str().unwrap();
        git(&dir, &["remote", "add", "origin", origin]);
        let publish = |dest: &str| WorkflowCall::PublishCandidate {
            id: id.clone(),
            version: w.version,
            head: d.head.clone(),
            origin: dest.into(),
            open_pr: false,
        };
        assert!(
            core.workflow_call(ActorRef::LocalUser, publish(origin))
                .await
                .is_err()
        );
        let mut settings = bot(&core, json!({"action":"profile"})).await.unwrap();
        settings["profile"]["autonomy"] = json!("deliver");
        bot(
            &core,
            json!({"action":"save","profile":settings["profile"],"version":settings["version"]}),
        )
        .await
        .unwrap();
        assert!(
            core.workflow_call(ActorRef::LocalUser, publish("changed"))
                .await
                .is_err()
        );
        assert!(git(&remote, &["for-each-ref"]).is_empty());
        let branch = core
            .workflow_call(ActorRef::LocalUser, publish(origin))
            .await
            .unwrap();
        assert_eq!(branch, format!("codex/dogcodes-{id}"));
        assert_eq!(
            git(&remote, &["rev-parse", branch.as_str().unwrap()]),
            d.head
        );
        assert!(
            core.workflow_call(ActorRef::LocalUser, publish(origin))
                .await
                .is_err()
        );
        store.rebuild_projections().unwrap();
        let restored = core.workflow(&id).await.unwrap();
        assert_eq!(restored.desk.unwrap().publication.unwrap().head, d.head);
        version = restored.version;
    }
    let adopt = || WorkflowCall::AdoptDelivery {
        id: id.clone(),
        version,
        head: d.head.clone(),
    };
    let conflict = dir.join(if dirty { "ui.js" } else { "local.txt" });
    fs::write(&conflict, "local").unwrap();
    assert!(
        core.workflow_call(ActorRef::LocalUser, adopt())
            .await
            .is_err()
    );
    assert!(!dir.join("api.js").exists());
    assert_eq!(fs::read_to_string(&conflict).unwrap(), "local");
    fs::remove_file(&conflict).unwrap();
    if dirty {
        fs::write(dir.join("新增.tsx"), "new unrelated edit").unwrap();
    }
    let adopted = core
        .workflow_call(ActorRef::LocalUser, adopt())
        .await
        .unwrap();
    assert_eq!(adopted["delivery"]["adopted"], d.head);
    assert_eq!(git(&dir, &["rev-parse", "HEAD"]), base);
    if dirty {
        assert_eq!(
            fs::read_to_string(dir.join("新增.tsx")).unwrap(),
            "new unrelated edit"
        );
        assert_eq!(
            fs::read_to_string(dir.join("member.js")).unwrap(),
            "module.exports=id=>id // current"
        );
        assert_eq!(
            git(&dir, &["show", ":member.js"]),
            "module.exports=id=>id // staged"
        );
    }
    assert_eq!(
        git(&dir, &["diff", "--cached", "--name-only"]),
        if dirty { "member.js" } else { "" }
    );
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
        source_head: None,
        ui_runtime: None,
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
        source_head: None,
        ui_runtime: None,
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
            source_head: None,
            ui_runtime: None,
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
