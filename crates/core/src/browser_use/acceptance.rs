//! Isolated, declarative acceptance cases. Only local application previews,
//! fixed browser operations and visible assertions. No arbitrary script,
//! shell, profile or external URL in a worker-authored case.
mod explore;
pub(crate) mod service;
use super::{Browser, Host, Page, TaskBrowser, project_key, runtime::BrowserRuntime};
use agent_domain::ProjectId;
use agent_protocol::workflow::UiRuntime;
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
        el.scrollIntoView({{block:"center",behavior:"instant"}});
        const r=el.getBoundingClientRect(), x=r.left+r.width/2, y=r.top+r.height/2;
        if(!r.width||!r.height||!el.checkVisibility({{opacityProperty:true,visibilityProperty:true}})||!el.contains(document.elementFromPoint(x,y)))return null;
        const text=el.innerText ?? el.textContent;
        if(expected!==null&&!text.includes(expected)) return null;
        return {{x,y}};
    }})({},{})"#,
        json!(selector),
        json!(expected)
    );
    let mut busy = 0;
    for _ in 0..40 {
        let response = match browser
            .call(
                "Runtime.evaluate",
                json!({"expression":expression,"returnByValue":true}),
            )
            .await
        {
            // Only retry observation. Never replay a timed out click or text input.
            Err(e)
                if e.starts_with("Chromium is still working on Runtime.evaluate") && busy < 2 =>
            {
                busy += 1;
                continue;
            }
            result => result?,
        };
        let point = &response["result"]["value"];
        if point["x"].is_number() && point["y"].is_number() {
            return Ok(point.clone());
        }
        tokio::time::sleep(Duration::from_millis(125)).await;
    }
    Err(format!("Visible element or text missing: {selector}"))
}

fn engine(browser: &Browser) -> &'static str {
    if browser.embedded() {
        "CEF"
    } else if browser.runtime_lock.is_some() {
        "Managed Chromium"
    } else {
        "Local Chromium"
    }
}

async fn run_case(
    task: &TaskBrowser,
    browser: &mut Browser,
    url: &str,
    case: &Case,
) -> Result<String, String> {
    let explore = crate::workflow::exploration::enabled(&case.id);
    if (explore && !case.steps.is_empty())
        || (!explore
            && (!(2..=32).contains(&case.steps.len())
                || !matches!(case.steps.last(), Some(Step::Expect { .. }))))
    {
        return Err("Require user action followed by a visible assertion".into());
    }
    let result = browser.call("Page.navigate", json!({"url":url})).await?;
    if let Some(id) = result["loaderId"].as_str() {
        browser.wait_for_document(id).await;
    }
    if explore {
        return explore::run(task, browser, url, &case.id).await;
    }
    let mut actions = 0;
    let mut assertions = 0;
    for (index, step) in case.steps.iter().enumerate() {
        let number = index + 1;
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
                locate(browser, selector, Some(text))
                    .await
                    .map_err(|err| format!("step {number}: {err}, expected {text:?}"))?;
                assertions += 1;
            }
            Step::Click { selector } | Step::Type { selector, .. } => {
                let point = locate(browser, selector, None)
                    .await
                    .map_err(|err| format!("step {number}: {err}"))?;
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
        engine(browser)
    ))
}

pub(crate) fn site(dir: &Path) -> Option<PathBuf> {
    let dir = dir.canonicalize().ok()?;
    [
        "dist/renderer",
        "dist-renderer",
        "out/renderer",
        "build/renderer",
        "dist",
        "build",
        "out",
        "renderer",
        "src/renderer",
        "",
    ]
    .into_iter()
    .map(|name| dir.join(name))
    .find(|root| {
        root.join("index.html").is_file() && root.canonicalize().is_ok_and(|p| p.starts_with(&dir))
    })
}

pub(crate) async fn verify(
    host: &Host,
    project: &ProjectId,
    dir: &Path,
    ids: &[String],
) -> Result<Vec<String>, String> {
    verify_runtime(host, project, dir, ids, None).await
}

pub(crate) async fn verify_runtime(
    host: &Host,
    project: &ProjectId,
    dir: &Path,
    ids: &[String],
    runtime: Option<UiRuntime>,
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
    let execute = async |url: &str| {
        let mut results = vec![];
        for case in &cases {
            if !task.allowed(None).await {
                return Err("Browser access disabled".into());
            }
            let mut page = Page::default();
            page.ensure_browser(
                &host.slots,
                None,
                task.runtime.as_ref(),
                task.requires_cef(),
            )
            .await
            .map_err(|_| {
                if task.requires_cef() {
                    "unavailable: built-in CEF browser unavailable"
                } else {
                    "Chromium unavailable"
                }
            })?;
            let mut browser = page.browser.take().ok_or("Chromium unavailable")?;
            let mut result = run_case(&task, &mut browser, url, case).await;
            if runtime.is_some() {
                let shot = capture(&task, &mut browser, url, dir, &case.id).await;
                if result.is_ok()
                    && let Err(e) = shot
                {
                    result = Err(format!("unavailable: screenshot: {e}"));
                }
            }
            let runtime_name = engine(&browser);
            browser.close().await;
            results.push(result.map_err(|e| {
                if e.starts_with("unavailable:")
                    || e.contains("Chromium is still working on")
                    || e.contains("Chromium stopped responding")
                {
                    format!("unavailable:{}: {e} [{runtime_name}]", case.id)
                } else {
                    format!("{}: {e} [{runtime_name}]", case.id)
                }
            })?);
        }
        Ok(results)
    };
    if let Some(runtime) = runtime.filter(|v| *v != UiRuntime::Static) {
        let (url, mut process) = service::launch(dir, runtime).await?;
        let result = tokio::select! {
            biased;
            _=process.wait()=>Err(format!("{runtime:?} exited during verification")),
            result=execute(&url)=>result,
        };
        let _ = process.terminate().await;
        return result;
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
    tokio::select! {()=server=>Err("Local preview stopped".into()),result=execute(&url)=>result}
}

async fn capture(
    task: &TaskBrowser,
    browser: &mut Browser,
    url: &str,
    dir: &Path,
    id: &str,
) -> Result<(), String> {
    use base64::Engine as _;
    if !task.allowed(None).await {
        return Err("Browser access disabled".into());
    }
    if !browser.metadata().await?["url"]
        .as_str()
        .is_some_and(|s| s.starts_with(url))
    {
        return Err("Page left preview".into());
    }
    let result = browser
        .call("Page.captureScreenshot", json!({"format":"png"}))
        .await?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(result["data"].as_str().ok_or("No preview screenshot")?)
        .map_err(|_| "Invalid preview screenshot")?;
    let folder = dir.join(".dogcodes-evidence");
    if folder.canonicalize().ok().as_ref() != Some(&folder) {
        return Err("Invalid evidence folder".into());
    }
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(folder.join(format!("{id}.png")))
        .await
        .map_err(|_| "Cannot save preview")?;
    file.write_all(&bytes)
        .await
        .map_err(|_| "Cannot write preview")?;
    file.flush().await.map_err(|_| "Cannot finish preview")?;
    if !task.allowed(None).await
        || !browser.metadata().await?["url"]
            .as_str()
            .is_some_and(|s| s.starts_with(url))
    {
        let _ = tokio::fs::remove_file(folder.join(format!("{id}.png"))).await;
        return Err("Page left preview or browser access disabled".into());
    }
    Ok(())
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
    async fn desktop_acceptance_requires_cef_without_launching_a_system_browser() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().canonicalize().unwrap();
        let host = super::Host {
            profiles: Some(dir.clone()),
            ..Default::default()
        };
        std::fs::create_dir(dir.join("tests")).unwrap();
        std::fs::write(dir.join("index.html"), "<button>Test</button>").unwrap();
        std::fs::write(
            dir.join("tests/dogcodes-ui.json"),
            r#"[{"id":"DC01","steps":[]}]"#,
        )
        .unwrap();
        let result = super::verify(
            &host,
            &agent_domain::ProjectId::new(),
            &dir,
            &["DC01".into()],
        )
        .await;
        assert_eq!(
            result.unwrap_err(),
            "unavailable: built-in CEF browser unavailable"
        );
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
        // Exercise a built Electron renderer without starting the Electron shell.
        let renderer = dir.join("out/renderer");
        std::fs::create_dir_all(&renderer).unwrap();
        std::fs::write(renderer.join("index.html"),r#"<button onclick="document.querySelector('output').textContent='42 points'">Add</button><output>0</output>"#).unwrap();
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
        std::fs::create_dir(dir.join(".dogcodes-evidence")).unwrap();
        std::fs::write(
            dir.join("package.json"),
            r#"{"scripts":{"start":"node server.cjs"}}"#,
        )
        .unwrap();
        std::fs::write(dir.join("server.cjs"),r#"
            require("node:http").createServer((req,res)=>{
                if(req.url==="/points") return res.end("42 points");
                res.setHeader("Content-Type","text/html");
                res.end(`<style>html{scroll-behavior:smooth}</style><div style="height:2400px"></div>
                  <button onclick="fetch('/points').then(r=>r.text()).then(t=>document.querySelector('output').innerText=t)">Add</button>
                  <output>0</output>`);
            }).listen(Number(process.env.PORT),process.env.HOST);
        "#).unwrap();
        let evidence = dir.join(".dogcodes-evidence/DC01.png");
        let runtime = Some(super::UiRuntime::NodeStart);
        let report = super::verify_runtime(&host, &project, &dir, &ids, runtime)
            .await
            .unwrap();
        assert!(report[0].contains(expected));
        assert!(image::image_dimensions(&evidence).unwrap().0 > 100);
        std::fs::remove_file(&evidence).unwrap();
        std::fs::write(&file, cases.replace("42 points", "wrong")).unwrap();
        assert!(
            super::verify_runtime(&host, &project, &dir, &ids, runtime)
                .await
                .unwrap_err()
                .contains("missing")
        );
        assert!(image::image_dimensions(&evidence).unwrap().0 > 100);
    }
}
