use super::*;
use agent_protocol::workflow::MailStatus;
use driver_api::{
    AgentDriver, DriverError, DriverEvent, DriverEventStream, PermissionCatalog, PromptRequest,
    SessionHandle, SessionRequest,
};
use futures::StreamExt;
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
pub(super) struct Worker(pub(super) agent_domain::ExecutorRef);
struct Steering(std::path::PathBuf);
#[async_trait::async_trait]
impl driver_api::TurnSteering for Steering {
    async fn send(&self, id: &str, text: &str) -> Result<driver_api::SteerDelivery, DriverError> {
        assert_eq!(text, "Do not change other files");
        let target = self.0.join(".dogcodes-ask-native.json");
        assert!(!target.exists(), "duplicate steering");
        fs::write(target, id).unwrap();
        Ok(driver_api::SteerDelivery::Accepted)
    }
}

const EXAMPLE: &str = r#"{"tool":"control_workflow","arguments":{"workflow":"selected","control":{"action":"cancel"}}}"#;
const POINTS_QUESTION: &str = "目前钵钵虾有哪些环节是扣积分的？";

// The live fixture includes unrelated files and multiple charge sites so an
// answer based on just the directory or the first file cannot pass.
fn add_billing_sources(root: &Path) {
    fs::create_dir_all(root.join("src/views")).unwrap();
    for i in 0..120 {
        fs::write(
            root.join(format!("src/views/Screen{i}.tsx")),
            "export default () => null",
        )
        .unwrap();
    }
    fs::write(
        root.join("src/billing.ts"),
        r#"
        export function charge(points: number, reason: string) {
            if (reason === "batch_download") return points - 381;
            if (reason === "image_translation") return points - 459;
            return points;
        }
    "#,
    )
    .unwrap();
    fs::write(
        root.join("src/creditPolicy.ts"),
        r#"
        export function onPurchase(points: number, action: string) {
            switch (action) {
                case "refresh_tracking": return points - 593;
                case "preview": return points;
                case "refund": return points + 593;
                default: return points;
            }
        }
    "#,
    )
    .unwrap();
}

// Only this disposable project and an empty in-memory inbox are visible to the bot.
async fn project_question(provider: Option<&str>) {
    let live = provider.is_some();
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("points.ts"),
        r#"
        export const printLabel = (points: number) => points - 137;
        export const exportInvoice = (points: number) => points - 263;
        export const preview = (points: number) => points;
    "#,
    )
    .unwrap();
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core = Arc::new(Core::new(store.clone()).with_history_query_program(mcp_program()));
    if live {
        add_billing_sources(dir.path());
    }
    let plan = test_plan(&core, dir.path().to_str().unwrap()).await;
    if provider == Some("codex") {
        let planner = codex_planner().await;
        register(&core, store.as_ref(), planner).await;
    } else if live {
        let executor = register_live_claude(&core, &store).await;
        let profile = json!({"name":"Milo","persona":"","systemPrompt":"","learn":true,"recall":true,"model":"opus","thinking":"medium","executor":executor});
        bot(
            &core,
            json!({"action":"save","version":0,"profile":profile}),
        )
        .await
        .unwrap();
    } else {
        register(&core, store.as_ref(), Arc::new(Worker(executor("fake")))).await;
    }
    let ask = |text: &str| {
        bot(
            &core,
            json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":u8::from(provider==Some("claude-code")),"text":text}),
        )
    };
    ask(POINTS_QUESTION).await.unwrap();
    let inbox = wait_bot(&core).await;
    let response = &inbox["items"][0]["data"]["response"];
    assert_eq!(
        response["readProjectId"],
        plan.project_id.as_str(),
        "{response}"
    );
    let tools = response["tools"].as_array().unwrap();
    assert!(
        tools.len() >= 2 && tools.iter().all(|t| t == "inspect_project"),
        "{response}"
    );
    let text = response["text"]
        .as_str()
        .unwrap_or_else(|| panic!("{response}"));
    if live {
        for fact in ["381", "459", "593"] {
            assert!(text.contains(fact), "{text}");
        }
    } else {
        assert_eq!(tools.len(), 2);
    }
    for fact in ["points.ts", "137", "263"] {
        assert!(text.contains(fact), "{text}");
    }
    if !live {
        ask("JSON example").await.unwrap();
        let inbox = wait_bot(&core).await;
        let response = &inbox["items"][0]["data"]["response"];
        assert_eq!(response["text"], EXAMPLE);
        assert!(response["dispatch"].is_null() && response["decision"].is_null());
        assert_eq!(response["tools"], json!([]));
    }
    assert!(core.workflows(false).await.unwrap().is_empty());
    assert!(core.bootstrap().await.unwrap().tasks.is_empty());
}

#[tokio::test]
async fn bot_answers_from_project_sources_and_never_executes_text() {
    project_question(None).await;
}

#[tokio::test]
#[ignore = "real Claude Code Opus, synthetic project only"]
async fn bot_live_claude_project_question() {
    project_question(Some("claude-code")).await;
}

#[tokio::test]
#[ignore = "real Codex MCP, synthetic project only"]
async fn bot_live_codex_project_question() {
    project_question(Some("codex")).await;
}

async fn directory_question(live: bool) {
    let fixture = tempfile::tempdir().unwrap();
    let client = fixture.path().join("client");
    let server = fixture.path().join("go-server");
    fs::create_dir_all(&client).unwrap();
    fs::create_dir_all(&server).unwrap();
    fs::write(client.join("points.ts"), "export const printLabel = (points: number) => points - 137; export const exportInvoice = (points: number) => points - 263;").unwrap();
    fs::write(
        server.join("billing.go"),
        "package server\nfunc deductForDelivery(points int) int {return points - 718}",
    )
    .unwrap();
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core = Arc::new(Core::new(store.clone()).with_history_query_program(mcp_program()));
    let plan = test_plan(&core, client.to_str().unwrap()).await;
    if live {
        let executor = register_live_claude(&core, &store).await;
        let profile = json!({"name":"Milo","persona":"","systemPrompt":"","learn":true,"recall":true,"model":"opus","thinking":"medium","executor":executor});
        bot(
            &core,
            json!({"action":"save","version":0,"profile":profile}),
        )
        .await
        .unwrap();
    } else {
        register(&core, store.as_ref(), Arc::new(Worker(executor("fake")))).await;
    }
    let send = |text: &str| {
        bot(
            &core,
            json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":u8::from(live),"text":text}),
        )
    };
    send(POINTS_QUESTION).await.unwrap();
    wait_bot(&core).await;
    send(&format!("后端代码在{}", server.display()))
        .await
        .unwrap();
    let inbox = wait_bot(&core).await;
    let answer = &inbox["items"][0]["data"]["response"];
    assert_eq!(answer["readDirectories"], json!(["go-server"]), "{answer}");
    assert!(
        answer["text"].as_str().unwrap_or_default().contains("718"),
        "{answer}"
    );
    assert_eq!(core.bootstrap().await.unwrap().projects.len(), 1);
    assert!(core.bootstrap().await.unwrap().tasks.is_empty());
    if live {
        return;
    }
    assert_eq!(answer["readProjectId"], plan.project_id.as_str());
    send("以后这个目录就是测试后端").await.unwrap();
    let inbox = wait_bot(&core).await;
    let note = &inbox["items"][0]["data"]["response"]["directoryLink"];
    assert!(note.as_str().unwrap().contains("go-server"));
    core.workflow_call(ActorRef::LocalUser,serde_json::from_value(json!({"type":"save_memory","id":agent_domain::MemoryId::new(),"kind":"note","version":0,"text":note})).unwrap()).await.unwrap();
    send("查询测试后端").await.unwrap();
    let inbox = wait_bot(&core).await;
    assert_eq!(
        inbox["items"][0]["data"]["response"]["readDirectories"],
        json!(["go-server"])
    );
    send(&format!("请修改测试目录 {}", server.display()))
        .await
        .unwrap();
    let inbox = wait_bot(&core).await;
    let message = &inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["event"] == "bot.reply")
        .unwrap()["data"];
    let dispatch = &message["response"]["dispatch"];
    assert_eq!(
        dispatch["directory"]["displayName"], "go-server",
        "{message}"
    );
    // The Bot adds the folder and starts the work without another step.
    assert_eq!(message["response"]["autoStart"], true);
    assert_eq!(core.bootstrap().await.unwrap().projects.len(), 2);
    let id: WorkflowId = serde_json::from_value(dispatch["id"].clone()).unwrap();
    assert_eq!(
        json!(core.workflow(&id).await.unwrap().plan.project_id),
        dispatch["directory"]["projectId"]
    );
    assert!(
        bot(
            &core,
            json!({"action":"start_directory","requestId":agent_domain::CommandId::new()})
        )
        .await
        .is_err()
    );
    // Starting it again from the chat does not add a second task.
    let started = bot(
        &core,
        json!({"action":"start_directory","requestId":message["requestId"]}),
    )
    .await
    .unwrap();
    assert_eq!(started["id"], dispatch["id"]);
    assert_eq!(core.workflows(false).await.unwrap().len(), 1);
    assert_eq!(core.bootstrap().await.unwrap().projects.len(), 2);
}

#[tokio::test]
async fn bot_temporary_directory() {
    directory_question(false).await;
}

#[tokio::test]
#[ignore = "Claude Code with two synthetic folders only"]
async fn bot_live_temporary_directory() {
    directory_question(true).await;
}

const DESKTOP_REQUEST: &str = "检查钵钵虾订单列表页面的 UI 和 UX，实际打开软件体验操作流程，找出最值得改进的三个问题，完成优化并重新打开软件验证效果。";

async fn codex_planner() -> Arc<dyn AgentDriver> {
    local_bot_driver(
        "codex",
        std::env::var_os("DOGCODES_BOT_BIN").unwrap().into(),
        std::env::var("DOGCODES_BOT_VERSION").unwrap(),
        None,
    )
    .await
}

// Synthetic metadata and files only. No actual device or worker runs before approval.
async fn desktop_proposal(live: bool) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("client");
    fs::create_dir_all(dir.join("src")).unwrap();
    git(&dir, &["init"]);
    fs::write(dir.join("package.json"), r#"{"name":"demo-store","scripts":{"test":"node --test"},"devDependencies":{"electron":"45"}}"#).unwrap();
    fs::write(
        dir.join("src/Orders.tsx"),
        "export const Orders = () => <h1>订单列表</h1>",
    )
    .unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-m", "synthetic desktop fixture"]);
    fs::write(
        dir.join("src/Orders.tsx"),
        "export const Orders = () => <main><h1>订单列表</h1><button>筛选</button></main>",
    )
    .unwrap();
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core = Arc::new(
        Core::new(store.clone())
            .with_history_query_program(mcp_program())
            .with_computer_use(
                temp.path().join("no-proxy"),
                temp.path().join("no-driver"),
                temp.path().join("cua"),
            ),
    );
    let planner: Arc<dyn AgentDriver> = if live {
        codex_planner().await
    } else {
        Arc::new(Worker(executor("fake")))
    };
    register(&core, store.as_ref(), planner).await;
    for id in ["claude-code", "kimi"] {
        register(&core, store.as_ref(), Arc::new(Worker(executor(id)))).await;
    }
    test_plan(&core, dir.to_str().unwrap()).await;
    let version = collaborate(&core).await;
    bot(&core,json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":version,"text":DESKTOP_REQUEST})).await.unwrap();
    let inbox = wait_bot(&core).await;
    let reply = bot_reply(&inbox);
    println!(
        "trace={} error={} reason={} correction={}",
        reply["tools"], reply["error"], reply["reason"], reply["correctionReason"]
    );
    let plan: Plan = serde_json::from_value(reply["dispatch"]["plan"].clone())
        .unwrap_or_else(|e| panic!("{e}: {reply}"));
    assert_eq!(reply["tools"][0], "inspect_project");
    assert!(plan.delivery.as_ref().unwrap().source_head.is_some());
    assert_eq!(
        reply["dispatch"]["plan"]["delivery"]["uiRuntime"],
        "electron"
    );
    assert!(
        plan.nodes
            .iter()
            .any(|node| node.kind == NodeKind::Implement)
    );
    assert!(plan.nodes.iter().any(|node| node.kind == NodeKind::Test));
    assert!(plan.nodes.iter().any(|node| node.kind == NodeKind::Review));
    assert!(core.workflows(false).await.unwrap().is_empty());
    assert!(core.bootstrap().await.unwrap().tasks.is_empty());
    if !live {
        assert_eq!(
            reply["planningTools"],
            json!(["inspect_project", "submit_plan", "submit_plan"])
        );
        assert_eq!(reply["tools"], json!(["inspect_project", "dispatch"]));
        assert_eq!(reply["correctionReason"], "mcp_rejected");
        assert!(!reply.to_string().contains("REJECTED_FIELD"));
        for text in ["重复错误依赖", "纠错时切换工具"] {
            bot(&core, json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":version,"text":text})).await.unwrap();
            let inbox = wait_bot(&core).await;
            let response = bot_reply(&inbox);
            assert_eq!(response["error"], "invalid_dispatch");
            assert!(response["decision"].is_null());
            assert!(response["dispatch"].is_null());
            assert!(core.workflows(false).await.unwrap().is_empty());
        }
    }
}

#[tokio::test]
async fn workflow_corrects_desktop_plan_after_inspection_without_dispatching() {
    desktop_proposal(false).await;
}

#[tokio::test]
#[ignore = "real Codex planning only, requires DOGCODES_BOT_BIN and DOGCODES_BOT_VERSION"]
async fn workflow_live_codex_desktop_proposal() {
    desktop_proposal(true).await;
}

#[async_trait::async_trait]
impl AgentDriver for Worker {
    fn executor(&self) -> &agent_domain::ExecutorRef {
        &self.0
    }
    fn driver_version(&self) -> &'static str {
        "fixture"
    }
    fn supports_tool_free_session(&self) -> bool {
        matches!(self.0.provider_id.as_str(), "fake" | "fake-alt")
    }
    fn supports_planning_mcp(&self) -> bool {
        true
    }
    async fn create_planning_session(
        &self,
        dir: &str,
        model: Option<&str>,
        thinking: Option<&str>,
        system: &str,
        server: Option<&driver_api::AppMcp>,
    ) -> Result<driver_api::SessionHandle, driver_api::DriverError> {
        if let Some(endpoint) = server {
            return Ok(driver_api::SessionHandle::new(
                serde_json::to_string(&endpoint.args).unwrap(),
            ));
        }
        self.create_orchestrator_session(dir, model, thinking, system)
            .await
    }
    async fn create_tool_free_session(
        &self,
        _: &str,
        _: Option<&str>,
        system: Option<&str>,
    ) -> Result<SessionHandle, DriverError> {
        assert!(system.is_some_and(|v| v.contains("maxReworks")
            || v.contains("Select relevant memory by meaning")
            || v.contains("independent UI tester")
            || v.contains("No tools are available")));
        Ok(SessionHandle::new("bot".into()))
    }
    async fn permission_catalog(&self, _: Option<&str>) -> Result<PermissionCatalog, DriverError> {
        Ok(PermissionCatalog::new(
            "default",
            &[
                ("full-access", "Full", "test only", true),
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
        let text = if matches!(provider, "fake" | "fake-alt") {
            let (body, unseen) = match r.prompt.split_once("\n\nThe attached images") {
                Some((body, _)) => (body, true),
                None => (r.prompt.as_str(), false),
            };
            let input: Value = serde_json::from_str(body).unwrap();
            if input["user"] == "图片不支持" && !r.attachments.is_empty() {
                return Err(DriverError::CapabilityUnavailable("no images".into()));
            }
            if let Some(files) = input["attachments"].as_array()
                && input["user"] != "按附件派发"
            {
                assert!(!r.prompt.contains("\"path\""), "location leaked");
                let shown = r.attachments.iter().map(|a| a.name.as_str());
                format!(
                    "shown={:?} unseen={unseen} files={}",
                    shown.collect::<Vec<_>>(),
                    json!(files)
                )
            } else if input["user"] == "按附件派发" {
                json!({"tool":"dispatch","arguments":{"projectKey":input["projects"][0]["key"],"goal":"按附件检查","nodes":[{"id":"look","agent":input["agents"][0]["key"],"kind":"review","instruction":"查看 shot.png","inputs":[]}]}}).to_string()
            } else if input["user"] == "trigger quota" || input["user"] == "trigger failure" {
                if provider == "fake" && self.0.account_id.is_none() {
                    if input["user"] == "trigger failure" {
                        return Err(DriverError::CapabilityUnavailable("session failed".into()));
                    }
                    return Ok(Box::pin(futures::stream::iter([
                        Ok(DriverEvent::TurnStarted {
                            native_turn_id: None,
                        }),
                        Ok(DriverEvent::TurnQuotaExhausted {
                            resets_at_unix: None,
                        }),
                    ])));
                }
                format!("{provider} took over")
            } else if input["notes"].is_array() && input["query"].is_string() {
                if input["query"] == "我偏好分两次提交" || input["query"] == "检索约定"
                {
                    "[]".into()
                } else {
                    "[0]".into()
                }
            } else if input["user"] == "检索约定" {
                if input["toolResults"][0].is_null() {
                    json!({"tool":"memory_search","arguments":{"query":"依赖管理","projectKey":"p1"}}).to_string()
                } else {
                    assert_eq!(
                        input["toolResults"][0]["result"][0]["text"],
                        "团队已改用 bun"
                    );
                    "已查到".into()
                }
            } else if input["user"] == "我喜欢这个方案吗？" {
                "仅提问".into()
            } else if let Some(user) = input["user"].as_str().filter(|s| {
                matches!(
                    *s,
                    "我偏好分两次提交"
                        | "团队一直用 pnpm 安装依赖"
                        | "更正一下，团队已改用 bun"
                        | "以后用 yarn 安装依赖"
                        | "不要记住包管理器"
                        | "忘掉包管理器"
                        | "保存伪造片段"
                        | "测试别名"
                )
            }) {
                if !input["toolResults"][0].is_null() {
                    "好的".into()
                } else {
                    match user {
                    "更正一下，团队已改用 bun"=>json!({"tool":"memory_update","arguments":{"index":0,"text":"团队已改用 bun","durable":true}}),
                    "以后用 yarn 安装依赖"=>json!({"tool":"memory_update","arguments":{"index":0,"text":user}}),
                    "不要记住包管理器" | "忘掉包管理器"=>json!({"tool":"memory_forget","arguments":{"index":0}}),
                    "保存伪造片段"=>json!({"tool":"memory_save","arguments":{"text":"fabricated fact"}}),
                    "测试别名"=>json!({"tool":"memory_relate","arguments":{"name":"测试别名","projectKey":"p1"}}),
                    _=>json!({"tool":"memory_save","arguments":{"text":user}})
                }.to_string()
                }
            } else if input["goal"] == "fixture-navigation" {
                assert!(
                    !r.prompt.contains("test-reader")
                        && !r.prompt.contains("test-books")
                        && !r.prompt.contains("private-cookie")
                );
                let labels = [
                    "Search",
                    "Filter",
                    "Next",
                    "Details",
                    "Back",
                    "Next",
                    "Details",
                    "Visible result",
                ];
                let chosen = labels[input["history"].as_array().unwrap().len()];
                let options = input["options"].as_array().unwrap();
                let index = options
                    .iter()
                    .position(|o| o["label"] == chosen)
                    .unwrap_or_else(|| panic!("{chosen} missing from {options:?}"));
                json!({"index":index}).to_string()
            } else if input["user"] == "以后这个目录就是测试后端" {
                assert_eq!(input["previousFolderForNaming"], "go-server");
                assert!(input["projects"][1].is_null());
                json!({"tool":"remember_directory","arguments":{"projectKey":"previous","name":"测试后端"}}).to_string()
            } else if input["projects"][1]["key"] == "d1"
                && input["projects"][1]["names"]
                    .to_string()
                    .contains("go-server")
            {
                let user = input["user"].as_str().unwrap();
                let results = input["toolResults"].as_array().unwrap();
                if user.starts_with("请修改") {
                    json!({"tool":"dispatch","arguments":{"projectKey":"d1","goal":"修改测试目录","nodes":[{"id":"edit","kind":"implement","agent":input["agents"][0]["key"],"instruction":"修改测试目录","inputs":[]}]}}).to_string()
                } else if results.is_empty() {
                    if user.starts_with("后端") {
                        assert_eq!(input["previousQuestion"], POINTS_QUESTION);
                    } else {
                        assert!(
                            input["projects"][1]["names"]
                                .to_string()
                                .contains("测试后端")
                        );
                    }
                    json!({"tool":"inspect_project","arguments":{"projectKey":"d1","query":"deduct"}}).to_string()
                } else if results.len() == 1 {
                    assert!(
                        results[0]["result"]["snippets"]["billing.go"]
                            .as_str()
                            .unwrap()
                            .contains("718")
                    );
                    json!({"tool":"inspect_project","arguments":{"projectKey":"p1","query":"printLabel"}}).to_string()
                } else {
                    assert!(
                        results[1]["result"]["snippets"]["points.ts"]
                            .as_str()
                            .unwrap()
                            .contains("137")
                    );
                    "后端 718，前端 137。".into()
                }
            } else if input["user"] == POINTS_QUESTION {
                let key = &input["projects"][0]["key"];
                let results = &input["toolResults"];
                if results[0].is_null() {
                    json!({"tool":"inspect_project","arguments":{"projectKey":key,"paths":[]}})
                        .to_string()
                } else if results[1].is_null() {
                    assert!(input["responseCorrection"].is_null());
                    assert_eq!(results[0]["result"]["files"][0], "points.ts");
                    json!({"tool":"inspect_project","arguments":{"projectKey":key,"paths":["points.ts"]}}).to_string()
                } else {
                    let source = results[1]["result"]["snippets"]["points.ts"]
                        .as_str()
                        .unwrap();
                    assert!(source.contains("137") && source.contains("263"));
                    "根据 points.ts：\n- 打印标签扣 137 分\n- 导出发票扣 263 分".into()
                }
            } else if input["user"] == "JSON example" {
                EXAMPLE.to_string()
            } else if input["user"] == DESKTOP_REQUEST {
                let key = &input["projects"][0]["key"];
                if input["toolResults"][0].is_null() {
                    json!({"tool":"inspect_project","arguments":{"projectKey":key,"paths":["src/Orders.tsx"]}}).to_string()
                } else {
                    let profile = &input["toolResults"][0]["result"];
                    assert_eq!(profile["dirty"], true);
                    assert!(
                        profile["snippets"]["src/Orders.tsx"]
                            .as_str()
                            .unwrap()
                            .contains("筛选")
                    );
                    let call = json!({"tool":"dispatch","arguments":{"projectKey":key,"goal":"优化订单列表并验证",
                        "nodes":[
                            {"id":"observe","agent":"a1","kind":"research","devices":["computer"],"instruction":"实际检查订单列表","inputs":[]},
                            {"id":"edit","agent":"a1","kind":"implement","instruction":"优化三个问题","inputs":["observe"]},
                            {"id":"verify","agent":"a2","kind":"test","instruction":"补回归测试","inputs":["edit"]},
                            {"id":"review","agent":"a2","kind":"review","instruction":"复核截图","inputs":["verify"]}],
                        "delivery":{"autonomous":true,"maxReworks":2,"criteria":[{"kind":"explore","label":"重新打开订单列表后可使用筛选"}]}}});
                    let mut bad = call["arguments"].clone();
                    bad["delivery"]["criteria"][0]["steps"] = json!(["REJECTED_FIELD"]);
                    assert_eq!(peer_call(h, "submit_plan", bad).await["isError"], true);
                    call.to_string()
                }
            } else if matches!(
                input["user"].as_str(),
                Some("重复错误依赖" | "纠错时切换工具")
            ) {
                let bad = json!({"projectKey":input["projects"][0]["key"],"goal":"审查","nodes":[{"id":"r","agent":"a1","kind":"review","instruction":"检查","inputs":["missing"]}]});
                assert_eq!(peer_call(h, "submit_plan", bad).await["isError"], true);
                if input["user"] == "纠错时切换工具" {
                    json!({"tool":"control_workflow","arguments":{"workflow":"selected","control":{"action":"pause"}}}).to_string()
                } else {
                    json!({"tool":"dispatch","arguments":{"projectKey":input["projects"][0]["key"],"goal":"审查",
                        "nodes":[{"id":"r","agent":"a1","kind":"review","instruction":"检查","inputs":["missing"]}]}}).to_string()
                }
            } else if let Some(kind) = input["signal"]["kind"].as_str() {
                match kind {
                    "failed"=>{
                        assert_eq!(input["signal"]["node"],"ledger");
                        assert_eq!(input["signal"]["reason"],"quota_exhausted");
                        assert_eq!(input["quotaAlternates"],json!(["ui"]));
                        json!({"action":"retry","summary":"交接未完成的积分流水","edits":[{"id":"ledger","template":"ui","inputs":[],"instruction":"保留原任务"}]})
                    }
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
                _ if r.prompt.contains("\"node\":\"ledger\"") => {
                    if r.prompt.contains("quota fixture") && !dir.join("ledger.js").exists() {
                        assert_eq!(provider, "claude-code");
                        fs::write(dir.join("ledger.js"), "// partial").unwrap();
                        return Ok(Box::pin(futures::stream::iter([
                            Ok(DriverEvent::TurnStarted {
                                native_turn_id: None,
                            }),
                            Ok(DriverEvent::TextDelta {
                                item_id: "partial".into(),
                                text: "partial ledger checkpoint".into(),
                            }),
                            Ok(DriverEvent::TurnQuotaExhausted {
                                resets_at_unix: None,
                            }),
                        ])));
                    }
                    if r.prompt.contains("quota fixture")
                        && fs::read_to_string(dir.join("ledger.js")).unwrap() == "// partial"
                    {
                        assert_eq!(provider, "antigravity");
                        assert!(r.prompt.contains("partial ledger checkpoint"));
                    }
                    assert!(dir.join("api.js").exists());
                    fs::write(dir.join("ledger.js"), "module.exports = []").unwrap();
                    "流水已完成".into()
                }
                "kimi" if r.prompt.contains("gate fixture") => {
                    json!({"verdict":"approved","head":"obsolete"}).to_string()
                }
                _ if r.prompt.contains("gate fixture") => {
                    if r.prompt.contains("transport fixture") {
                        if !dir.join("feature.js").exists() {
                            fs::write(dir.join("feature.js"), "// partial").unwrap();
                            return Ok(Box::pin(futures::stream::iter([
                                Ok(DriverEvent::TurnStarted {
                                    native_turn_id: None,
                                }),
                                Ok(DriverEvent::TextDelta {
                                    item_id: "partial".into(),
                                    text: "saved feature draft".into(),
                                }),
                                Ok(DriverEvent::TurnFailed {
                                    reason: "agent_connection_failed".into(),
                                }),
                            ])));
                        }
                        assert_eq!(
                            fs::read_to_string(dir.join("feature.js")).unwrap(),
                            "// partial"
                        );
                        assert!(r.prompt.contains("saved feature draft"));
                    }
                    fs::write(dir.join("feature.js"), "module.exports = 1;").unwrap();
                    "done".into()
                }
                _ if r.prompt.contains("resume fixture") => {
                    assert_eq!(r.permission_mode.as_deref(), Some("full-access"));
                    if dir.join("draft.js").exists() {
                        assert_eq!(fs::read_to_string(dir.join("draft.js")).unwrap(), "draft");
                        assert!(r.prompt.contains("checkpoint progress"), "missing handoff");
                        assert!(r.prompt.contains("Do not change other files"));
                        fs::write(dir.join("draft.js"), "finished").unwrap();
                        "done".into()
                    } else {
                        fs::write(dir.join("draft.js"), "draft").unwrap();
                        let path = dir.join(".dogcodes-ask-stop.json");
                        return Ok(Box::pin(
                            futures::stream::iter([
                                Ok(DriverEvent::TurnStarted {
                                    native_turn_id: None,
                                }),
                                Ok(DriverEvent::TextDelta {
                                    item_id: "progress".into(),
                                    text: "checkpoint progress".into(),
                                }),
                            ])
                            .chain(futures::stream::once(
                                async move {
                                    while !path.exists() {
                                        tokio::time::sleep(std::time::Duration::from_millis(10))
                                            .await;
                                    }
                                    Ok(DriverEvent::TurnInterrupted {
                                        summary: "cancelled".into(),
                                    })
                                },
                            )),
                        ));
                    }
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
                        if r.prompt.contains("积分余额显示单位") {
                            "module.exports = '积分余额'"
                        } else if corrected {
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
                    let proof = r
                        .prompt
                        .lines()
                        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
                        .find(|v| v.get("contributors").is_some())
                        .unwrap();
                    let records = proof["contributors"].as_array().unwrap();
                    assert!(r.prompt.contains("\"reviewDiff\":"));
                    assert!(
                        r.prompt
                            .contains("diff --git a/points.test.js b/points.test.js")
                    );
                    assert!(!r.prompt.contains("使用 git diff"));
                    for (id, provider) in [
                        ("api", "claude-code"),
                        ("ui", "antigravity"),
                        ("tests", "codex"),
                    ] {
                        assert!(
                            records
                                .iter()
                                .any(|v| v["step"] == id && v["provider"] == provider)
                        );
                    }
                    assert!(!proof.to_string().contains("installationId"));
                    assert!(!proof.to_string().contains("accountId"));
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
        let text = if text == EXAMPLE {
            text
        } else {
            fixture_turn(h, text).await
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
    async fn turn_steering(&self, h: &SessionHandle) -> Option<Arc<dyn driver_api::TurnSteering>> {
        let path = Path::new(&h.native_session_id);
        if path.join("draft.js").exists() {
            Some(Arc::new(Steering(path.to_owned())))
        } else {
            None
        }
    }
    async fn interrupt(&self, h: &SessionHandle) -> Result<(), DriverError> {
        let path = Path::new(&h.native_session_id);
        if path.join("draft.js").is_file() {
            fs::write(path.join(".dogcodes-ask-stop.json"), "{}").unwrap();
        }
        Ok(())
    }
    async fn shutdown(&self, _: SessionHandle) -> Result<(), DriverError> {
        Ok(())
    }
}

#[tokio::test]
async fn points_delivery_requires_real_green_tests_and_current_review() {
    points(false, false, false, false).await;
}
#[tokio::test]
async fn points_workflow_snapshot_preserves_drafts_and_applies_only_agent_changes() {
    points(false, true, false, false).await;
}
#[tokio::test]
async fn points_group_waits_for_verified_import_and_replays() {
    points(true, false, false, false).await;
}
#[tokio::test]
async fn workflow_shadow_points_delivery_preserves_user_files() {
    points(false, false, true, false).await;
}
#[tokio::test]
async fn points_review_reopens_only_owner_and_downstream_then_verifies_again() {
    points(false, false, false, true).await;
}
async fn points(group: bool, dirty: bool, folder: bool, review: bool) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("shop");
    fs::create_dir(&dir).unwrap();

    fs::write(dir.join("member.js"), "module.exports=id=>id").unwrap();
    fs::write(dir.join("package.json"), "{}").unwrap();
    let base = if folder {
        fs::write(dir.join(".env"), "private").unwrap();
        String::new()
    } else {
        git(&dir, &["init"]);
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-m", "base"]);
        git(&dir, &["rev-parse", "HEAD"])
    };
    if dirty {
        fs::write(dir.join("member.js"), "module.exports=id=>id // staged").unwrap();
        git(&dir, &["add", "member.js"]);
        fs::write(dir.join("member.js"), "module.exports=id=>id // current").unwrap();
        fs::write(dir.join("新增.tsx"), "local draft").unwrap();
    }
    let original = (!folder).then(|| git(&dir, &["status", "--porcelain"]));
    let db = temp.path().join("history.db");
    let mut store = Arc::new(SqliteStore::open(&db).unwrap());
    let mut core = Arc::new(
        Core::new(store.clone())
            .with_history_query_program(mcp_program())
            .with_conversation_drafts(temp.path().join("scratch")),
    );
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
    let phone = ActorRef::PairedDevice(agent_domain::DeviceId::new());
    let request_id = agent_domain::CommandId::new();
    if group {
        core.workflow_call(
            phone.clone(),
            WorkflowCall::PhoneAsk {
                request_id: request_id.clone(),
                text,
            },
        )
        .await
        .unwrap();
    } else {
        // The fixture edits the plan before it starts, so propose it first.
        let version = collaborate(&core).await;
        bot(
        &core,
        json!({"action":"send","requestId":agent_domain::CommandId::new(),"version":version,"text":text}),
    )
    .await
    .unwrap();
    }
    let inbox = wait_bot(&core).await;
    let response = bot_reply(&inbox);
    let mut plan: Plan = serde_json::from_value(response["dispatch"]["plan"].clone())
        .unwrap_or_else(|e| panic!("{e} {response}"));
    if !group {
        // Collaboration turns off repair rounds. Restore the requested ones.
        plan.delivery.as_mut().unwrap().max_reworks = 2;
    }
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
    assert_eq!(plan.delivery.as_ref().unwrap().shadow.is_some(), folder);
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
    if folder {
        plan.goal.push_str(" quota fixture");
    }
    if group {
        let proposal = |confirm| WorkflowCall::PhoneProposal {
            request_id: request_id.clone(),
            confirm,
        };
        let other = ActorRef::PairedDevice(agent_domain::DeviceId::new());
        assert!(core.workflow_call(other, proposal(None)).await.is_err());
        let preview = core
            .workflow_call(phone.clone(), proposal(None))
            .await
            .unwrap();
        assert_eq!(preview["writes"], true);
        assert_eq!(preview["projects"].as_array().unwrap().len(), 2);
        assert!(
            core.workflow_call(phone.clone(), proposal(Some("stale".into())))
                .await
                .is_err()
        );
        assert!(
            core.start_workflow(&id, phone.clone(), plan.clone())
                .await
                .is_err()
        );
        let token = preview["token"].as_str().unwrap().to_owned();
        for _ in 0..2 {
            let result = core
                .workflow_call(phone.clone(), proposal(Some(token.clone())))
                .await
                .unwrap();
            assert_eq!(result["started"], id.as_str());
        }
        assert_eq!(core.workflow(&id).await.unwrap().actor, phone);
        let child_id = &plan.supervision.as_ref().unwrap().companions[0].id;
        for _ in 0..10 {
            core.reconcile_workflows().await.unwrap();
            if core.workflow(child_id).await.is_ok() {
                break;
            }
        }
        let current = core.workflow(&id).await.unwrap();
        let stopped = core
            .control_workflow(&id, current.version, Control::Cancel)
            .await
            .unwrap();
        assert_eq!(stopped.status, Status::Cancelled);
        let child = finish(&core, child_id).await;
        assert!(child.cancelled_by_parent);
        assert_eq!(child.status, Status::Cancelled);
        core.control_workflow(&id, stopped.version, Control::Continue)
            .await
            .unwrap();
        core.reconcile_workflows().await.unwrap();
        let child = core.workflow(child_id).await.unwrap();
        assert!(!child.cancelled_by_parent);
        assert_eq!(child.status, Status::Active);
    } else {
        if review {
            plan.delivery.as_mut().unwrap().max_reworks = 3;
        }
        core.start_workflow(&id, ActorRef::LocalUser, plan)
            .await
            .unwrap();
    }
    let mut before_restart = false;
    if folder {
        tokio::time::timeout(std::time::Duration::from_secs(75),async {
            loop {
                core.reconcile_workflows().await.unwrap();
                let w=core.workflow(&id).await.unwrap();
                before_restart |= w.occupied() >= 2;
                if matches!(w.current("ledger").map(|a|&a.phase),Some(Phase::Failed { reason,.. }) if reason=="quota_exhausted") {
                    break;
                }
                assert!(!w.finished() && w.status!=Status::NeedsAttention, "{w:?}");
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        }).await.unwrap();
        drop(core);
        drop(store);
        store = Arc::new(SqliteStore::open(&db).unwrap());
        store.rebuild_projections().unwrap();
        core = Arc::new(
            Core::new(store.clone())
                .with_history_query_program(mcp_program())
                .with_conversation_drafts(temp.path().join("scratch")),
        );
        for provider in ["fake", "claude-code", "antigravity", "codex", "kimi"] {
            core.register_driver(Arc::new(Worker(executor(provider))))
                .await;
        }
    }
    let (w, parallel) = wait_delivery(&core, &id).await;
    assert_eq!(w.status, Status::Completed, "{w:?}");
    store.rebuild_projections().unwrap();
    assert_eq!(core.workflow(&id).await.unwrap(), w);
    let d = w.delivery.as_ref().unwrap();
    assert!(d.ready && (parallel || before_restart));
    let metrics = core
        .workflow_call(
            ActorRef::LocalUser,
            WorkflowCall::Metrics { id: id.clone() },
        )
        .await
        .unwrap();
    assert_eq!(metrics["verified"], true);
    assert_eq!(metrics["reworks"], 2);
    assert_eq!(metrics["quotaFailures"], usize::from(folder));
    if folder {
        assert!(metrics["restoredAttempts"].as_u64().unwrap() >= 1);
    }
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
    assert_eq!(w.attempts["ledger"].len(), 2 + usize::from(folder));
    if folder {
        let attempts = &w.attempts["ledger"];
        assert!(attempts[1].resume_tree.is_some());
        assert_eq!(attempts[1].inputs, attempts[0].inputs);
        assert_eq!(attempts[1].executor, Some(executor("antigravity")));
    }
    assert_eq!(w.plan.revision, if folder { 3 } else { 2 });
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
    let memories = core
        .workflow_call(
            ActorRef::LocalUser,
            WorkflowCall::Memories {
                project_id: Some(w.plan.project_id.clone()),
            },
        )
        .await
        .unwrap();
    assert!(
        memories
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["meta"]["source"] == "verified"
                && n["text"].as_str().unwrap().contains("node")),
        "{memories}"
    );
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
    assert_eq!(
        d.rework_owners,
        std::collections::BTreeSet::from(["ui".to_string()])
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
    if let Some(original) = original {
        assert_eq!(git(&dir, &["status", "--porcelain"]), original);
    } else {
        assert!(!candidate.join(".env").exists());
    }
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
    if review {
        let line = diff
            .as_str()
            .unwrap()
            .lines()
            .position(|line| line.starts_with("+module.exports") && line.contains("积分"))
            .unwrap();
        let call = |version: u64, owner: &str, row: usize| {
            WorkflowCall::ReviewCandidate {
            id:id.clone(),version,head:d.head.clone(),
            notes:serde_json::from_value(json!([{"owner":owner,"text":"改进积分余额显示单位","anchor":{"kind":"line","row":row}}])).unwrap()
        }
        };
        for rejected in [
            call(w.version - 1, "ui", line),
            call(w.version, "audit", line),
            call(w.version, "ui", 0),
        ] {
            assert!(
                core.workflow_call(ActorRef::LocalUser, rejected)
                    .await
                    .is_err()
            );
        }
        assert!(
            core.workflow_call(phone, call(w.version, "ui", line))
                .await
                .is_err()
        );
        let reopened = core
            .workflow_call(ActorRef::LocalUser, call(w.version, "ui", line))
            .await
            .unwrap();
        assert_eq!(reopened["status"], "active");
        assert!(reopened["desk"]["approved"].is_null());
        assert_eq!(reopened["delivery"]["ready"], false);
        assert!(
            core.workflow_call(ActorRef::LocalUser, call(w.version, "ui", line))
                .await
                .is_err()
        );
        let (after, _) = wait_delivery(&core, &id).await;
        assert_eq!(after.status, Status::Completed, "{after:?}");
        let result = after.delivery.as_ref().unwrap();
        assert_ne!(result.head, d.head);
        assert_eq!(after.attempts["ui"].len(), 3);
        assert_eq!(after.attempts["api"], w.attempts["api"]);
        assert_eq!(after.attempts["ledger"], w.attempts["ledger"]);
        assert_eq!(after.attempts["tests"].len(), 4);
        assert_eq!(after.attempts["audit"].len(), 3);
        assert_eq!(
            after.desk.as_ref().unwrap().approved.as_ref(),
            Some(&result.head)
        );
        assert!(
            result
                .checks
                .iter()
                .any(|c| c.round == 4 && c.exit == Some(0))
        );
        store.rebuild_projections().unwrap();
        assert_eq!(core.workflow(&id).await.unwrap(), after);
        assert!(!dir.join("ui.js").exists());
        return;
    }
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
    if folder {
        assert!(!dir.join(".git").exists());
    } else {
        assert_eq!(git(&dir, &["rev-parse", "HEAD"]), base);
    }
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
    } else if !group && !folder {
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
            base_branch: None,
        };
        // Profiles saved while publishing had its own switch still load.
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
    let adopt = || {
        if group {
            WorkflowCall::AdoptGroup {
                id: id.clone(),
                version,
                head: d.head.clone(),
            }
        } else {
            WorkflowCall::AdoptDelivery {
                id: id.clone(),
                version,
                head: d.head.clone(),
            }
        }
    };
    if group {
        let conn = store.connection.lock().unwrap();
        conn.execute_batch("CREATE TEMP TRIGGER fail_receipt BEFORE INSERT ON events WHEN NEW.event_type='workflow.adopted' AND EXISTS(SELECT 1 FROM events WHERE event_type='workflow.adopted') BEGIN SELECT RAISE(ABORT,'synthetic second receipt failure'); END;").unwrap();
    }
    if group {
        assert!(
            core.workflow_call(ActorRef::LocalUser, adopt())
                .await
                .is_err()
        );
        store
            .connection
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER fail_receipt;")
            .unwrap();
        for path in [&dir, &temp.path().join("service")] {
            assert_eq!(git(path, &["status", "--porcelain"]), "");
        }
        assert!(
            core.workflow(&desk.imports[0].id)
                .await
                .unwrap()
                .delivery
                .unwrap()
                .adopted
                .is_none()
        );
    }
    let conflict = dir.join(if dirty || folder {
        "ui.js"
    } else {
        "local.txt"
    });
    fs::write(&conflict, "local").unwrap();
    assert!(
        core.workflow_call(ActorRef::LocalUser, adopt())
            .await
            .is_err()
    );
    assert!(!dir.join("api.js").exists());
    assert_eq!(fs::read_to_string(&conflict).unwrap(), "local");
    fs::remove_file(&conflict).unwrap();
    if dirty || folder {
        fs::write(dir.join("新增.tsx"), "new unrelated edit").unwrap();
    }
    let adopted = core
        .workflow_call(ActorRef::LocalUser, adopt())
        .await
        .unwrap();
    assert_eq!(adopted["delivery"]["adopted"], d.head);
    if group {
        assert_eq!(
            core.workflow_call(ActorRef::LocalUser, adopt())
                .await
                .unwrap(),
            adopted
        );
        assert_eq!(
            core.workflow(&desk.imports[0].id)
                .await
                .unwrap()
                .delivery
                .unwrap()
                .adopted
                .as_ref(),
            Some(&desk.imports[0].head)
        );
        assert!(temp.path().join("service/api.js").exists());
    }
    if folder {
        assert!(!dir.join(".git").exists());
    } else {
        assert_eq!(git(&dir, &["rev-parse", "HEAD"]), base);
    }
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
    if folder {
        assert_eq!(
            fs::read_to_string(dir.join("新增.tsx")).unwrap(),
            "new unrelated edit"
        );
        assert_eq!(fs::read_to_string(dir.join(".env")).unwrap(), "private");
    } else {
        assert_eq!(
            git(&dir, &["diff", "--cached", "--name-only"]),
            if dirty { "member.js" } else { "" }
        );
    }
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
    let undo = || WorkflowCall::UndoAdoption {
        id: id.clone(),
        version: adopted["version"].as_u64().unwrap(),
        head: d.head.clone(),
    };
    assert!(
        core.workflow_call(
            ActorRef::PairedDevice(agent_domain::DeviceId::new()),
            undo()
        )
        .await
        .is_err()
    );
    let api = dir.join("api.js");
    let applied = fs::read(&api).unwrap();
    if group {
        store.connection.lock().unwrap().execute_batch(
            "CREATE TEMP TRIGGER fail_undo BEFORE INSERT ON events WHEN NEW.event_type='workflow.adoption_undone' BEGIN SELECT RAISE(ABORT,'synthetic undo receipt failure'); END;"
        ).unwrap();
        assert!(
            core.workflow_call(ActorRef::LocalUser, undo())
                .await
                .is_err()
        );
        store
            .connection
            .lock()
            .unwrap()
            .execute_batch("DROP TRIGGER fail_undo;")
            .unwrap();
        assert_eq!(fs::read(&api).unwrap(), applied);
        assert_eq!(
            core.workflow(&id)
                .await
                .unwrap()
                .delivery
                .unwrap()
                .adopted
                .as_ref(),
            Some(&d.head)
        );
    }
    fs::write(&api, "user edits").unwrap();
    assert!(
        core.workflow_call(ActorRef::LocalUser, undo())
            .await
            .is_err()
    );
    assert_eq!(fs::read_to_string(&api).unwrap(), "user edits");
    fs::write(&api, applied).unwrap();
    if !folder {
        git(&dir, &["add", "api.js"]);
        assert!(
            core.workflow_call(ActorRef::LocalUser, undo())
                .await
                .is_err()
        );
        git(&dir, &["restore", "--staged", "api.js"]);
    }
    let reverted = core
        .workflow_call(ActorRef::LocalUser, undo())
        .await
        .unwrap();
    assert!(reverted["delivery"]["adopted"].is_null());
    assert!(!api.exists());
    assert!(
        core.workflow_call(ActorRef::LocalUser, undo())
            .await
            .is_err()
    );
    if dirty || folder {
        assert_eq!(
            fs::read_to_string(dir.join("新增.tsx")).unwrap(),
            "new unrelated edit"
        );
    }
    if dirty {
        assert_eq!(
            git(&dir, &["show", ":member.js"]),
            "module.exports=id=>id // staged"
        );
    }
    if group {
        assert!(temp.path().join("service/api.js").exists());
    }
    store.rebuild_projections().unwrap();
    assert!(
        core.workflow(&id)
            .await
            .unwrap()
            .delivery
            .unwrap()
            .adopted
            .is_none()
    );
    core.workflow_call(
        ActorRef::LocalUser,
        WorkflowCall::AdoptDelivery {
            id: id.clone(),
            version: reverted["version"].as_u64().unwrap(),
            head: d.head.clone(),
        },
    )
    .await
    .unwrap();
    assert!(api.exists());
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
    let core = Arc::new(
        Core::new(store.clone())
            .with_history_query_program(mcp_program())
            .with_conversation_drafts(tmp.path().join("scratch")),
    );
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
        shadow: None,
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
        shadow: None,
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
    let core = Arc::new(
        Core::new(store.clone())
            .with_history_query_program(mcp_program())
            .with_conversation_drafts(tmp.path().join("scratch")),
    );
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
    for (test, issue, rounds, interrupted) in [
        (None, "missing_test_evidence", 1, false),
        // Fail the first real Node check inside the private checkout only.
        // A successful retry must reach review with the original contribution.
        (
            Some(
                r#"const fs = require('node:fs');
            const sentinel = require('node:path').resolve('..', 'first-check');
            if (!fs.existsSync(sentinel)) {
                fs.writeFileSync(sentinel, 'once', {flag:'wx'});
                throw Error('ENOSPC: no space left on device');
            }
            fs.unlinkSync(sentinel);
            require('node:assert').equal(require('./feature'),1)"#,
            ),
            "review_unverified",
            1,
            false,
        ),
        (Some("throw Error('failed')"), "rework_limit", 2, false),
        (
            Some("require('node:assert').strictEqual(require('./feature'),1)"),
            "review_unverified",
            1,
            true,
        ),
        (
            Some("require('node:assert').equal(require('./feature'),1)"),
            "review_unverified",
            1,
            false,
        ),
    ] {
        plan.nodes[0].instruction = if interrupted {
            "transport fixture"
        } else {
            "implement"
        }
        .into();
        if let Some(test) = test {
            fs::write(dir.join("gate.test.js"), test).unwrap();
        }
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-m", "test version"]);
        plan.delivery = Some(DeliveryPolicy {
            shadow: None,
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
        assert_eq!(
            w.attempts["a"].len(),
            usize::from(rounds) + usize::from(interrupted)
        );
        if interrupted {
            assert!(
                matches!(&w.attempts["a"][0].phase,Phase::Failed{reason,retry_at:Some(_)} if reason=="agent_connection_failed")
            );
            assert!(w.attempts["a"][1].resume_tree.is_some());
        }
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

#[tokio::test]
async fn workflow_stop_requires_manual_retry_and_restores_work_and_context() {
    stopped_worker(false).await;
}

#[tokio::test]
async fn cancelled_flow_restores_workspace() {
    stopped_worker(true).await;
}

async fn stopped_worker(cancel_flow: bool) {
    use agent_protocol::workflow::{Check, DeliveryPolicy};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    git(dir, &["init"]);
    fs::write(dir.join("package.json"), "{}").unwrap();
    fs::write(
        dir.join("base.test.js"),
        "require('node:test')('base',()=>{});",
    )
    .unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-m", "fixture"]);
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let scratch = tempfile::tempdir().unwrap();
    let core = Arc::new(
        Core::new(store.clone())
            .with_history_query_program(mcp_program())
            .with_conversation_drafts(scratch.path().join("drafts")),
    );
    register(
        &core,
        store.as_ref(),
        Arc::new(Worker(executor("claude-code"))),
    )
    .await;
    let id = WorkflowId::new();
    let mut plan = test_plan(&core, dir.to_str().unwrap()).await;
    plan.nodes.truncate(1);
    plan.deliverable = "a".into();
    let node = &mut plan.nodes[0];
    node.kind = NodeKind::Implement;
    node.instruction = "resume fixture".into();
    node.executor = executor("claude-code");
    node.access = Access::Write;
    node.permission_mode = "full-access".into();
    plan.delivery = Some(DeliveryPolicy {
        shadow: None,
        base: git(dir, &["rev-parse", "HEAD"]),
        source_head: None,
        ui_runtime: None,
        checks: vec![Check::Node],
        max_reworks: 0,
        candidates: false,
    });
    assert!(
        core.start_workflow(&id, ActorRef::LocalUser, plan.clone())
            .await
            .is_err()
    );
    plan.full_access = true;
    assert!(
        core.start_workflow(&id, ActorRef::LocalUser, plan.clone())
            .await
            .is_err()
    );
    let mut profile = bot(&core, json!({"action":"profile"})).await.unwrap()["profile"].clone();
    profile["fullAccess"] = json!(true);
    bot(
        &core,
        json!({"action":"save","version":0,"profile":profile}),
    )
    .await
    .unwrap();
    core.start_workflow(&id, ActorRef::LocalUser, plan)
        .await
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(25), async {
        loop {
            core.reconcile_workflows().await.unwrap();
            if let Some(task) = core.bootstrap().await.unwrap().tasks.into_iter().next()
                && let Some(run) = task.active_primary_run
                && run.state == agent_domain::RunState::Running
                && !crate::CoreRepository::task_events_of_types(
                    store.as_ref(),
                    &task.task_id,
                    0,
                    i64::MAX as u64,
                    &["message.delta"],
                    1,
                )
                .await
                .unwrap()
                .is_empty()
            {
                assert_eq!(run.permission_mode.as_deref(), Some("full-access"));
                let live=core.workflow(&id).await.unwrap();
                if live.messages.is_empty(){
                    if live.current("a").is_none_or(|a|a.binding.is_none()) {continue;}
                    let instruction=json!({"action":"instruct","id":id,"version":live.version,"nodeId":"a","text":"Do not change other files","requestId":agent_domain::CommandId::new()});
                    bot(&core,instruction.clone()).await.unwrap();
                    bot(&core,instruction).await.unwrap();
                    continue;
                }
                assert_eq!(live.messages.len(),1);
                match live.messages[0].status{
                    MailStatus::Queued|MailStatus::Native=>{tokio::time::sleep(std::time::Duration::from_millis(10)).await;continue;},
                    MailStatus::Accepted=>(),
                    status=>panic!("unexpected receipt {status:?}"),
                }
                if cancel_flow {
                    core.control_workflow(&id,live.version,Control::Cancel).await.unwrap();
                    break;
                }
                let mut cmd =
                    CommandEnvelope::local(CoreCommand::CancelTurn(agent_protocol::CancelTurn {
                        task_id: task.task_id,
                        turn_id: run.turn_id,
                        run_id: run.run_id,
                    }));
                cmd.expected_stream_version = Some(task.stream_version);
                if core.execute(cmd).await.is_ok() {
                    break;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    let stopped = finish(&core, &id).await;
    if cancel_flow {
        assert_eq!(stopped.status, Status::Cancelled);
        assert!(matches!(
            stopped.current("a").unwrap().phase,
            Phase::Cancelled
        ));
        assert_eq!(core.reconcile_workflows().await.unwrap(), 0);
        store.rebuild_projections().unwrap();
        assert_eq!(stopped, core.workflow(&id).await.unwrap());
        let request = || WorkflowCall::Control {
            id: id.clone(),
            version: stopped.version,
            control: Control::Continue,
        };
        assert!(
            core.workflow_call(
                ActorRef::PairedDevice(agent_domain::DeviceId::new()),
                request()
            )
            .await
            .is_err()
        );
        let root = Path::new(&stopped.delivery.as_ref().unwrap().directory);
        let old = root.join(stopped.current("a").unwrap().task_id.as_str());
        let moved = root.join("temporarily-offline");
        fs::rename(&old, &moved).unwrap();
        assert!(
            core.workflow_call(ActorRef::LocalUser, request())
                .await
                .is_err()
        );
        assert_eq!(stopped, core.workflow(&id).await.unwrap());
        fs::rename(&moved, &old).unwrap();
        let continued = core
            .control_workflow(&id, stopped.version, Control::Continue)
            .await
            .unwrap();
        assert_eq!(continued.plan, stopped.plan);
        assert_eq!(continued.status, Status::Active);
        assert!(
            core.control_workflow(&id, stopped.version, Control::Continue)
                .await
                .is_err()
        );
    } else {
        assert!(
            matches!(&stopped.current("a").unwrap().phase,Phase::Failed{reason,retry_at:None} if reason=="user_stopped")
        );
        assert_eq!(core.reconcile_workflows().await.unwrap(), 0);
        core.control_workflow(
            &id,
            stopped.version,
            Control::Retry {
                node_id: "a".into(),
            },
        )
        .await
        .unwrap();
    }
    let (done, _) = wait_delivery(&core, &id).await;
    assert_eq!(done.status, Status::Completed, "{:?}", done.current("a"));
    assert!(done.current("a").unwrap().resume_tree.is_some());
    assert_eq!(
        done.delivery.as_ref().unwrap().directory,
        stopped.delivery.as_ref().unwrap().directory
    );
    assert_eq!(done.attempts["a"].len(), 2);
    assert!(!dir.join("draft.js").exists());
    store.rebuild_projections().unwrap();
    assert_eq!(done, core.workflow(&id).await.unwrap());
}

#[cfg(feature = "live-probes")]
#[tokio::test]
#[ignore = "local headless Chromium and loopback fixture only"]
async fn workflow_fixture_navigation_headless() {
    use agent_protocol::workflow::{Criterion, Requirement, Supervision, TestProfile};
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().canonicalize().unwrap();
    fs::create_dir(dir.join("tests")).unwrap();
    fs::create_dir(dir.join(".dogcodes-evidence")).unwrap();
    fs::write(
        dir.join("tests/dogcodes-ui.json"),
        r#"[{"id":"DC01","steps":[]}]"#,
    )
    .unwrap();
    fs::write(
        dir.join("package.json"),
        r#"{"scripts":{"start":"node server.cjs"}}"#,
    )
    .unwrap();
    fs::write(dir.join("server.cjs"),r#"
const {HOST,PORT,DOGCODES_TEST_ACCOUNT:account,DOGCODES_TEST_DATASET:data,DOGCODES_TEST_ID:id}=process.env;
require('http').createServer((req,res)=>{
  res.setHeader('Content-Type','text/html');
  if(account!=='test-reader'||data!=='test-books') return res.end('<h1>Sign in</h1>');
  const cookie='private-cookie='+id;
  if(req.url==='/result') return res.end(req.headers.cookie===cookie?'Visible result':'Sign in');
  res.setHeader('Set-Cookie',cookie+'; HttpOnly; SameSite=Strict');
  res.end(`<main><input type="search" oninput="if(this.value==='42') next()"></main>
  <script>let i=0;function next(){
    let label=['Filter','Next','Details','Back','Next','Details'][i++];
    document.querySelector('main').innerHTML=label?'<button aria-pressed="false" onclick="next()">'+label+'</button>':'<output>Pending</output>';
    if(!label) fetch('/result').then(r=>r.text()).then(t=>document.querySelector('output').textContent=t)
  }</script>`);
}).listen(+PORT,HOST);
"#).unwrap();
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core = Arc::new(Core::new(store.clone()).with_history_query_program(mcp_program()));
    register(&core, store.as_ref(), Arc::new(Worker(executor("fake")))).await;
    let mut plan = test_plan(&core, dir.to_str().unwrap()).await;
    plan.supervision = Some(Box::new(Supervision {
        executor: executor("fake"),
        assessment: None,
        backup_executor: None,
        takeover_executors: vec![],
        model: None,
        thinking: None,
        criteria: vec![Criterion {
            label: "fixture-navigation".into(),
            kind: Requirement::Explore,
        }],
        max_minutes: 10,
        max_starts: 5,
        max_turns: 5,
        stall_minutes: 1,
        recall: false,
        delay_minutes: 0,
        patrol_minutes: 0,
        patrol_count: 0,
        watch_pr: None,
        parent: None,
        companions: vec![],
    }));
    let mut fixture = TestProfile {
        project_id: ProjectId::new(),
        account: "test-reader".into(),
        dataset: "test-books".into(),
        search: "42".into(),
    };
    assert!(
        core.probe_test_session(&dir, &plan, Some(&fixture))
            .await
            .unwrap_err()
            .contains("invalid test profile")
    );
    let reason = core
        .probe_test_session(&dir, &plan, None)
        .await
        .unwrap_err();
    assert!(reason.contains("explorer needs user"), "{reason}");
    fs::rename(
        dir.join(".dogcodes-evidence/DC01.png"),
        dir.join("before.png"),
    )
    .unwrap();
    fixture.project_id = plan.project_id.clone();
    let trace = core
        .probe_test_session(&dir, &plan, Some(&fixture))
        .await
        .unwrap();
    assert!(trace[0].contains("fill Search → click Filter → click Next → click Details → click Back → click Next → click Details → expect Visible result"));
    assert!(!trace.join("").contains("private-cookie"));
    assert_ne!(
        fs::read(dir.join("before.png")).unwrap(),
        fs::read(dir.join(".dogcodes-evidence/DC01.png")).unwrap()
    );
}
