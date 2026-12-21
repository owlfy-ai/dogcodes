//! Files attached to a Bot message reach the Bot's model and the assigned agents.
use super::*;
use agent_domain::{AttachmentIntegrity, PromptAttachment};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn file(dir: &std::path::Path, name: &str, mime: &str, bytes: &[u8]) -> PromptAttachment {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    PromptAttachment {
        name: name.into(),
        path: path.to_string_lossy().into_owned(),
        mime_type: mime.into(),
        integrity: Some(AttachmentIntegrity {
            sha256: hex::encode(Sha256::digest(bytes)),
            byte_length: bytes.len() as u64,
        }),
        delivered_path: None,
    }
}

fn message(plan: &Plan, text: &str, files: &[&PromptAttachment]) -> Value {
    let mut call = json!({"action":"send","version":0,"requestId":agent_domain::CommandId::new(),"projectId":plan.project_id,"text":text});
    if !files.is_empty() {
        call["attachments"] = json!(files);
    }
    call
}

async fn ask(core: &Arc<Core>, call: Value) -> Value {
    bot(core, call).await.unwrap();
    wait_bot(core).await["items"][0]["data"]["response"].clone()
}

#[tokio::test]
async fn bot_reads_attachments_and_passes_them_to_a_dispatch() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let core = Arc::new(Core::new(store.clone()).with_history_query_program(mcp_program()));
    register(
        &core,
        store.as_ref(),
        Arc::new(delivery::Worker(executor("fake"))),
    )
    .await;
    let plan = test_plan(&core, dir.path().to_str().unwrap()).await;
    let shot = file(dir.path(), "shot.png", "image/png", b"\x89PNG\r\n\x1a\nx");
    let log = file(
        dir.path(),
        "error.log",
        "text/plain",
        "第 42 行出错".as_bytes(),
    );

    // The files alone are a complete message, and name the chat.
    let first = message(&plan, "", &[&shot, &log]);
    let reply = ask(&core, first.clone()).await;
    let text = reply["text"].as_str().unwrap_or_else(|| panic!("{reply}"));
    assert!(text.contains("shown=[\"shot.png\"] unseen=false"), "{text}");
    assert!(text.contains("第 42 行出错"), "{text}");
    let inbox = wait_bot(&core).await;
    let sent = inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["event"] == "bot.user")
        .unwrap();
    assert_eq!(sent["data"]["attachments"], json!([shot, log]));
    // Resending is recognised, unless the files differ.
    bot(&core, first.clone()).await.unwrap();
    let mut changed = first;
    changed["attachments"] = json!([shot]);
    assert!(bot(&core, changed).await.is_err());

    // A model without image input still answers, and is told what is missing.
    let reply = ask(&core, message(&plan, "图片不支持", &[&shot])).await;
    let text = reply["text"].as_str().unwrap_or_else(|| panic!("{reply}"));
    assert!(text.contains("shown=[] unseen=true"), "{text}");

    // A follow-up keeps the latest files, and so do the agents it assigns.
    let reply = ask(&core, message(&plan, "按附件派发", &[])).await;
    assert_eq!(
        reply["dispatch"]["plan"]["attachments"],
        json!([shot]),
        "{reply}"
    );

    // A new chat starts without them.
    bot(
        &core,
        json!({"action":"reset","requestId":agent_domain::CommandId::new()}),
    )
    .await
    .unwrap();
    let reply = ask(&core, message(&plan, "按附件派发", &[])).await;
    assert!(
        reply["dispatch"]["plan"].is_object() && reply["dispatch"]["plan"]["attachments"].is_null(),
        "{reply}"
    );
}

#[tokio::test]
async fn bot_rejects_attachments_it_cannot_verify() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (core, _, plan) = setup(&store).await;
    let good = file(dir.path(), "a.txt", "text/plain", b"a");
    let mut unverified = good.clone();
    unverified.integrity = None;
    let mut redirected = good.clone();
    redirected.delivered_path = Some("/etc/hosts".into());
    let mut altered = good.clone();
    altered.integrity.as_mut().unwrap().sha256 = "0".repeat(64);
    for item in [&unverified, &redirected, &altered] {
        assert!(bot(&core, message(&plan, "看看", &[item])).await.is_err());
        let mut plan = plan.clone();
        plan.attachments = vec![item.clone()];
        assert!(
            core.start_workflow(&WorkflowId::new(), ActorRef::LocalUser, plan)
                .await
                .is_err()
        );
    }
    assert!(bot(&core, message(&plan, " ", &[])).await.is_err());
    let mut paired = plan.clone();
    paired.attachments = vec![good];
    assert!(
        core.start_workflow(
            &WorkflowId::new(),
            ActorRef::PairedDevice(agent_domain::DeviceId::new()),
            paired
        )
        .await
        .is_err()
    );
    assert_eq!(wait_bot(&core).await["items"], json!([]));
}

#[tokio::test]
async fn every_step_receives_the_request_attachments() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(SqliteStore::open_in_memory().unwrap());
    let (core, driver, mut plan) = setup(&store).await;
    plan.attachments = vec![file(dir.path(), "spec.md", "text/markdown", b"# spec")];
    let id = WorkflowId::new();
    core.start_workflow(&id, ActorRef::LocalUser, plan.clone())
        .await
        .unwrap();
    assert_eq!(finish(&core, &id).await.status, Status::Completed);
    let requests = driver.received_requests().await;
    assert_eq!(requests.len(), 4);
    for request in requests {
        assert_eq!(request.attachments, plan.attachments);
    }
}
