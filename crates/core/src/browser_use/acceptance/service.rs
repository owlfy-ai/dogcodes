//! Only fixed launchers selected at confirmation, on a new loopback port.
//! Dropping the scope (including cancellation) retires the entire process group.
use agent_protocol::workflow::UiRuntime;
use process_scope::OwnedChild;
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

fn entry(root: &Path) -> Option<String> {
    let data = std::fs::read(root.join("package.json")).ok()?;
    let manifest: serde_json::Value = serde_json::from_slice(&data).ok()?;
    let arg = manifest["scripts"]["start"]
        .as_str()?
        .trim()
        .strip_prefix("node ")?
        .trim();
    if arg.starts_with('-')
        || !matches!(Path::new(arg).extension()?.to_str()?, "js" | "mjs" | "cjs")
        || !arg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b))
        || Path::new(arg).is_absolute()
        || arg.split('/').any(|s| s == "..")
    {
        return None;
    }
    let path = root.join(arg);
    (path.is_file() && path.canonicalize().ok()?.starts_with(root)).then(|| arg.to_owned())
}

async fn ready(port: u16) -> Option<()> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.ok()?;
    stream
        .write_all(
            format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .await
        .ok()?;
    let mut header = [0; 12];
    stream.read_exact(&mut header).await.ok()?;
    (header.starts_with(b"HTTP/1.") && matches!(header[9], b'2' | b'3')).then_some(())
}

pub(crate) async fn launch(
    root: &Path,
    runtime: UiRuntime,
) -> Result<(String, OwnedChild), String> {
    let port = TcpListener::bind(("127.0.0.1", 0))
        .await
        .and_then(|s| s.local_addr())
        .map_err(|_| "Local preview unavailable")?
        .port();
    let number = port.to_string();
    let mut cmd = tokio::process::Command::new("node");
    match runtime {
        UiRuntime::Next => cmd.args([
            "node_modules/next/dist/bin/next",
            "start",
            "-H",
            "127.0.0.1",
            "-p",
            &number,
        ]),
        UiRuntime::Vite => cmd.args([
            "node_modules/vite/bin/vite.js",
            "--host",
            "127.0.0.1",
            "--port",
            &number,
            "--strictPort",
        ]),
        UiRuntime::NodeStart => {
            cmd.arg(entry(root).ok_or("unavailable: Expected start script node <local entry.js>")?)
        }
        _ => return Err("Invalid web runtime".into()),
    };
    cmd.current_dir(root)
        .env_clear()
        .env("HOST", "127.0.0.1")
        .env("PORT", &number)
        .env("CI", "1")
        .env("BROWSER", "none")
        .env("NEXT_TELEMETRY_DISABLED", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    for var in ["PATH", "TMPDIR", "TEMP", "SystemRoot", "LANG"] {
        if let Some(v) = std::env::var_os(var) {
            cmd.env(var, v);
        }
    }
    if let Some(path) = agent_runtime::current_path() {
        cmd.env("PATH", path);
    }
    crate::workflow::journey::configure(&mut cmd);
    let mut child = OwnedChild::spawn_without_terminal(cmd)
        .map_err(|_| "unavailable: Node runtime")?
        .quick_retirement();
    let probe = async {
        loop {
            if matches!(
                tokio::time::timeout(Duration::from_secs(2), ready(port)).await,
                Ok(Some(()))
            ) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(125)).await;
        }
    };
    tokio::select! {
        biased;
        status=child.wait()=> return Err(format!("{runtime:?} exited before readiness ({status:?})")),
        ()=probe=>{},
        ()=tokio::time::sleep(Duration::from_secs(45))=>return Err(format!("{runtime:?} did not serve / on HOST and PORT within 45s")),
    }
    Ok((format!("http://127.0.0.1:{port}/"), child))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_shell_flags_or_external_entries() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        std::fs::write(root.join("app.js"), "").unwrap();
        for start in [
            "node --require app.js",
            "node ../app.js",
            "node app.js && node app.js",
            "node /app.js",
            "node app.js",
        ] {
            std::fs::write(
                root.join("package.json"),
                serde_json::json!({"scripts":{"start":start}}).to_string(),
            )
            .unwrap();
            assert_eq!(entry(&root).is_some(), start == "node app.js");
        }
    }
}
