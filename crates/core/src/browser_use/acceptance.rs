//! Isolated, declarative acceptance cases. Only a loopback static build,
//! fixed browser operations and visible assertions. No arbitrary script,
//! shell, profile or external URL in a worker-authored case.
use super::{Browser, Host, Page, TaskBrowser, project_key, runtime::BrowserRuntime};
use agent_domain::ProjectId;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    id: String,
    steps: Vec<Step>,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Step {
    Click { selector: String },
    Type { selector: String, text: String },
    Expect { selector: String, text: String },
}

async fn serve(stream: TcpStream, root: &Path) -> Option<()> {
    let mut reader = BufReader::new(stream);
    let mut request = String::new();
    for _ in 0..60 {
        let mut line = String::new();
        if reader.read_line(&mut line).await.ok()? == 0 || line.len() > 8192 {
            return None;
        }
        if request.is_empty() {
            request.push_str(&line);
        }
        if line == "\r\n" {
            break;
        }
    }
    let mut parts = request.split_whitespace();
    if parts.next()? != "GET" {
        return None;
    }
    let route = parts.next()?.split('?').next()?.strip_prefix('/')?;
    let file = if route.is_empty() {
        "index.html"
    } else {
        route
    };
    if file
        .split('/')
        .any(|s| s.starts_with('.') || s.is_empty() || s.contains(['\\', ':']))
    {
        return None;
    }
    let path = root.join(file).canonicalize().ok()?;
    if !path.starts_with(root) || !path.is_file() || path.metadata().ok()?.len() > 16 * 1024 * 1024
    {
        return None;
    }
    let mime = match path.extension()?.to_str()? {
        "html" => "text/html; charset=UTF-8",
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ico" => "image/x-icon",
        _ => return None,
    };
    let bytes = tokio::fs::read(path).await.ok()?;
    let mut socket = reader.into_inner();
    socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Security-Policy: default-src 'self' 'unsafe-inline' data: blob:; connect-src 'self'; frame-src 'none'; object-src 'none'; form-action 'self'; base-uri 'self'\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",bytes.len()).as_bytes()).await.ok()?;
    socket.write_all(&bytes).await.ok()
}

async fn locate(
    browser: &mut Browser,
    selector: &str,
    expected: Option<&str>,
) -> Result<Value, String> {
    if selector.trim().is_empty()
        || selector.len() > 512
        || expected.is_some_and(|s| s.trim().is_empty() || s.len() > 512)
    {
        return Err("Invalid selector or assertion".into());
    }
    let expression = format!(
        r#"((sel,expected)=>{{
        const el=document.querySelector(sel); if(!el)return null;
        el.scrollIntoView({{block:"center"}});
        const r=el.getBoundingClientRect(), x=r.left+r.width/2, y=r.top+r.height/2;
        if(!r.width||!r.height||!el.checkVisibility({{opacityProperty:true,visibilityProperty:true}})||!el.contains(document.elementFromPoint(x,y)))return null;
        const text=el.innerText ?? el.textContent;
        if(expected!==null&&!text.includes(expected)) return null;
        return {{x,y}};
    }})({},{})"#,
        json!(selector),
        json!(expected)
    );
    for _ in 0..40 {
        let response = browser
            .call(
                "Runtime.evaluate",
                json!({"expression":expression,"returnByValue":true}),
            )
            .await?;
        let point = &response["result"]["value"];
        if point["x"].is_number() && point["y"].is_number() {
            return Ok(point.clone());
        }
        tokio::time::sleep(Duration::from_millis(125)).await;
    }
    Err(format!("Visible element or text missing: {selector}"))
}

async fn run_case(
    task: &TaskBrowser,
    browser: &mut Browser,
    url: &str,
    case: &Case,
) -> Result<String, String> {
    if !(2..=32).contains(&case.steps.len())
        || !matches!(case.steps.last(), Some(Step::Expect { .. }))
    {
        return Err("Require user action followed by a visible assertion".into());
    }
    let result = browser.call("Page.navigate", json!({"url":url})).await?;
    if let Some(id) = result["loaderId"].as_str() {
        browser.wait_for_document(id).await;
    }
    let mut actions = 0;
    let mut assertions = 0;
    for step in &case.steps {
        if !task.allowed(None).await {
            return Err("Browser access disabled".into());
        }
        if !browser.metadata().await?["url"]
            .as_str()
            .is_some_and(|s| s.starts_with(url))
        {
            return Err("Page left preview".into());
        }
        match step {
            Step::Expect { selector, text } => {
                locate(browser, selector, Some(text)).await?;
                assertions += 1;
            }
            Step::Click { selector } | Step::Type { selector, .. } => {
                let point = locate(browser, selector, None).await?;
                for kind in ["mousePressed", "mouseReleased"] {
                    browser.call("Input.dispatchMouseEvent",json!({"type":kind,"x":point["x"],"y":point["y"],"button":"left","clickCount":1})).await?;
                }
                if let Step::Type { text, .. } = step {
                    if text.len() > 1024 {
                        return Err("Input too long".into());
                    }
                    browser
                        .call("Input.insertText", json!({"text":text}))
                        .await?;
                }
                actions += 1;
            }
        }
    }
    if actions == 0 {
        return Err("UI case needs an interaction".into());
    }
    Ok(format!(
        "{} {} · {actions} actions, {assertions} visible assertions",
        case.id,
        if browser.embedded() {
            "CEF"
        } else if browser.runtime_lock.is_some() {
            "Managed Chromium"
        } else {
            "Local Chromium"
        }
    ))
}

fn site(dir: &Path) -> Option<PathBuf> {
    ["dist", "dist/renderer", "dist-renderer", "build", "out", ""]
        .into_iter()
        .map(|name| dir.join(name))
        .find(|root| {
            root.join("index.html").is_file()
                && root.canonicalize().is_ok_and(|p| p.starts_with(dir))
        })
}

pub(crate) async fn verify(
    host: &Host,
    project: &ProjectId,
    dir: &Path,
    ids: &[String],
) -> Result<Vec<String>, String> {
    // Use the same runtime, access rules and page capacity as Browser Use.
    // A private page never attaches to a conversation or claims a named profile.
    let task = TaskBrowser {
        policy: Some(host.policy.clone()),
        runtime: host.profiles.as_deref().map(BrowserRuntime::new),
        ..TaskBrowser::default()
    };
    let _ = task.project.set(project_key(project));
    if !task.allowed(None).await {
        return Err("Browser access disabled".into());
    }
    let file = dir.join("tests/dogcodes-ui.json");
    if !file
        .metadata()
        .is_ok_and(|m| m.is_file() && m.len() <= 65536)
        || file.canonicalize().ok().as_ref() != Some(&file)
    {
        return Err("Missing tests/dogcodes-ui.json".into());
    }
    let cases: Vec<Case> = serde_json::from_slice(
        &tokio::fs::read(&file)
            .await
            .map_err(|_| "Cannot read UI cases")?,
    )
    .map_err(|_| "Invalid UI case format")?;
    if cases.len() != ids.len() || !ids.iter().all(|id| cases.iter().any(|c| c.id == *id)) {
        return Err("UI cases do not cover requested criteria".into());
    }
    let root = site(dir).ok_or("No static web build found")?;
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|_| "Local preview unavailable")?;
    let url = format!(
        "http://{}/",
        listener.local_addr().map_err(|_| "Missing local address")?
    );
    let server = async {
        while let Ok((socket, _)) = listener.accept().await {
            let root = root.clone();
            tokio::spawn(async move {
                let _ = tokio::time::timeout(Duration::from_secs(3), serve(socket, &root)).await;
            });
        }
    };
    let execute = async {
        let mut results = vec![];
        for case in &cases {
            if !task.allowed(None).await {
                return Err("Browser access disabled".into());
            }
            let mut page = Page::default();
            page.ensure_browser(&host.slots, None, task.runtime.as_ref(), false)
                .await
                .map_err(|_| "Chromium unavailable")?;
            let mut browser = page.browser.take().ok_or("Chromium unavailable")?;
            let result = run_case(&task, &mut browser, &url, case).await;
            browser.close().await;
            results.push(result.map_err(|e| format!("{}: {e}", case.id))?);
        }
        Ok(results)
    };
    tokio::select! {()=server=>Err("Local preview stopped".into()),result=execute=>result}
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    #[ignore = "requires local Chromium"]
    async fn acceptance_click_and_visible_text() {
        exercise(super::Host::default(), "Local Chromium").await;
    }

    #[tokio::test]
    #[ignore = "requires DOGCODES_TEST_CEF_PROFILES containing the installed browser runtime"]
    async fn acceptance_uses_installed_cef() {
        let profiles = std::env::var_os("DOGCODES_TEST_CEF_PROFILES").unwrap();
        exercise(
            super::Host {
                profiles: Some(profiles.into()),
                ..Default::default()
            },
            "CEF",
        )
        .await;
    }

    #[tokio::test]
    async fn acceptance_respects_project_and_global_access() {
        let host = super::Host::default();
        let id = agent_domain::ProjectId::new();
        for key in ["global".to_owned(), super::project_key(&id)] {
            host.policy.lock().await.insert(key, false);
            assert_eq!(
                super::verify(&host, &id, std::path::Path::new("."), &[])
                    .await
                    .unwrap_err(),
                "Browser access disabled"
            );
            host.policy.lock().await.clear();
        }
    }
    async fn exercise(host: super::Host, expected: &str) {
        let project = agent_domain::ProjectId::new();
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().canonicalize().unwrap();
        std::fs::create_dir(dir.join("tests")).unwrap();
        std::fs::write(dir.join("index.html"),r#"<button onclick="document.querySelector('output').textContent='42 points'">Add</button><output>0</output>"#).unwrap();
        let cases = r#"[{"id":"DC01","steps":[{"action":"click","selector":"button"},{"action":"expect","selector":"output","text":"42 points"}]}]"#;
        let file = dir.join("tests/dogcodes-ui.json");
        std::fs::write(&file, cases).unwrap();
        let ids = ["DC01".into()];
        let report = super::verify(&host, &project, &dir, &ids).await.unwrap();
        assert!(
            report[0].contains("1 visible") && report[0].contains(expected),
            "{report:?}"
        );
        println!("{}", report[0]);
        std::fs::write(&file, cases.replace("42 points", "wrong")).unwrap();
        assert!(
            super::verify(&host, &project, &dir, &ids)
                .await
                .unwrap_err()
                .contains("missing")
        );
    }
}
