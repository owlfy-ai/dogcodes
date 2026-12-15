//! One disposable scenario per acceptance pass. Only a project already approved
//! as a Node preview can be started as a dependency of a live exploration.
use super::delivery::git;
use agent_protocol::workflow::{Plan, Requirement, Status, UiRuntime};
use process_scope::OwnedChild;
use std::path::PathBuf;

#[derive(Clone)]
struct Scenario {
    id: String,
    data: PathBuf,
    urls: Vec<String>,
}
tokio::task_local! {static SCENARIO: Scenario;}
pub(crate) fn configure(cmd: &mut tokio::process::Command) {
    let _ = SCENARIO.try_with(|s| {
        cmd.env("DOGCODES_TEST_ID", &s.id)
            .env("DOGCODES_TEST_DATA", &s.data);
        for (i, url) in s.urls.iter().enumerate() {
            cmd.env(format!("DOGCODES_TEST_API_{}", i + 1), url);
            if i == 0 {
                cmd.env("DOGCODES_TEST_API", url)
                    .env("VITE_DOGCODES_TEST_API", url);
            }
        }
    });
}

// Loopback on the Android emulator is the guest. Only translate the fixed
// host address, and never copy the host data path into an application build.
pub(crate) fn flutter(cmd: &mut tokio::process::Command, android: bool) {
    let _ = SCENARIO.try_with(|s| {
        cmd.arg(format!("--dart-define=DOGCODES_TEST_ID={}", s.id));
        for (i, url) in s.urls.iter().enumerate() {
            let endpoint = if android {
                url.replacen("127.0.0.1", "10.0.2.2", 1)
            } else {
                url.clone()
            };
            cmd.arg(format!(
                "--dart-define=DOGCODES_TEST_API_{}={endpoint}",
                i + 1
            ));
            if i == 0 {
                cmd.arg(format!("--dart-define=DOGCODES_TEST_API={endpoint}"));
            }
        }
    });
}

pub(super) async fn run(
    core: &crate::Core,
    p: &Plan,
    work: impl Future<Output = Result<Vec<String>, String>>,
) -> Result<Vec<String>, String> {
    let Some(s) = p
        .supervision
        .as_ref()
        .filter(|s| s.criteria.iter().any(|c| c.kind == Requirement::Explore))
    else {
        return work.await;
    };
    let companions = s
        .companions
        .iter()
        .filter(|c| {
            c.plan.delivery.as_ref().and_then(|d| d.ui_runtime) == Some(UiRuntime::NodeStart)
        })
        .collect::<Vec<_>>();
    if companions.is_empty() {
        return work.await;
    }
    let temp = tempfile::tempdir().map_err(|_| "unavailable: test data directory")?;
    let mut scenario = Scenario {
        id: uuid::Uuid::new_v4().to_string(),
        data: temp.path().into(),
        urls: vec![],
    };
    let mut processes: Vec<OwnedChild> = vec![];
    let mut sources = vec![];
    for c in companions {
        let child = core
            .workflow(&c.id)
            .await
            .map_err(|_| "unavailable: dependency missing")?;
        let d = child
            .delivery
            .as_ref()
            .filter(|d| {
                child.status == Status::Completed
                    && d.ready
                    && child.plan.project_id == c.plan.project_id
                    && child.plan.delivery == c.plan.delivery
                    && child.desk.as_ref().and_then(|desk| desk.approved.as_ref()) == Some(&d.head)
            })
            .ok_or("unavailable: unapproved dependency")?;
        let root = git::candidate(d);
        git::checkout(d, &root, &d.head)
            .await
            .map_err(|_| "unavailable: dependency changed")?;
        let (url, process) = SCENARIO
            .scope(
                scenario.clone(),
                crate::browser_use::acceptance::service::launch(&root, UiRuntime::NodeStart),
            )
            .await
            .map_err(|e| format!("unavailable: dependency launch {e}"))?;
        scenario.urls.push(url);
        processes.push(process);
        sources.push(format!("{}@{}", c.id, d.head));
    }
    let info = format!("scenario {} · {}", scenario.id, sources.join(", "));
    let result = SCENARIO.scope(scenario, work).await;
    for mut process in processes {
        if tokio::time::timeout(std::time::Duration::from_millis(5), process.wait())
            .await
            .is_ok()
        {
            return Err(format!("unavailable: dependency exited · {info}"));
        }
        let _ = process.terminate().await;
    }
    let mut rows = result.map_err(|e| format!("{e} · {info}"))?;
    rows.push(info);
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser_use::acceptance::service::launch;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    #[tokio::test]
    async fn two_services_share_only_this_scenario_and_exit_together() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let app = |name: &str, code: &str| {
            let dir = root.join(name);
            std::fs::create_dir(&dir).unwrap();
            std::fs::write(
                dir.join("package.json"),
                r#"{"scripts":{"start":"node server.cjs"}}"#,
            )
            .unwrap();
            std::fs::write(dir.join("server.cjs"), code).unwrap();
            dir
        };
        let api = app(
            "api",
            r"const {HOST,PORT,DOGCODES_TEST_ID:id,DOGCODES_TEST_DATA:data}=process.env;
require('fs').writeFileSync(data+'/fixture',id);
require('http').createServer((_,res)=>res.end(id)).listen(+PORT,HOST)",
        );
        let web = app(
            "web",
            r"const {HOST,PORT,DOGCODES_TEST_API:api,DOGCODES_TEST_DATA:data}=process.env;
const http=require('http');
http.createServer((_,res)=>http.get(api,r=>{r.on('data',b=>res.end(b.toString()+'-'+require('fs').readFileSync(data+'/fixture')))})).listen(+PORT,HOST)",
        );
        let mut scope = Scenario {
            id: "ORDER-17".into(),
            data: root,
            urls: vec![],
        };
        let (url, mut service) = SCENARIO
            .scope(scope.clone(), launch(&api, UiRuntime::NodeStart))
            .await
            .unwrap();
        scope.urls.push(url);
        let (url, mut client) = SCENARIO
            .scope(scope.clone(), launch(&web, UiRuntime::NodeStart))
            .await
            .unwrap();
        let mut conn =
            tokio::net::TcpStream::connect(url.trim_start_matches("http://").trim_end_matches('/'))
                .await
                .unwrap();
        conn.write_all(b"GET / HTTP/1.0\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut result = String::new();
        conn.read_to_string(&mut result).await.unwrap();
        assert!(result.contains("ORDER-17-ORDER-17"));
        let mut cmd = tokio::process::Command::new("flutter");
        SCENARIO
            .scope(scope, async { flutter(&mut cmd, true) })
            .await;
        assert!(
            cmd.as_std()
                .get_args()
                .any(|s| s.to_string_lossy().contains("10.0.2.2"))
        );
        assert!(SCENARIO.try_with(|_| ()).is_err());
        client.terminate().await.unwrap();
        service.terminate().await.unwrap();
    }
}
