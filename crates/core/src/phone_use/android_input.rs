//! Persistent Android input. `adb shell input tap|swipe|keyevent|text` starts a
//! new Android runtime for each event, hundreds of milliseconds every time. The
//! bundled `Input` helper (android/Input.java) runs once per device as the adb
//! shell and injects touches and keys as they arrive on its standard input, like
//! scrcpy's controller. It runs through the device host's own adb, so local, SSH
//! and physical devices share it; a device that cannot run it keeps `input`.
use super::driver::Driver;
use agent_runtime::Pipe;
use process_scope::{OwnedChild, ProcessInput, ProcessOutput};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    sync::{Mutex, mpsc, oneshot},
    task::JoinHandle,
};

const HELPER: &[u8] = include_bytes!("android/input.dex");
const START_TIMEOUT: Duration = Duration::from_secs(15);
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);
/// After a device fails to start the helper, use `input` for a while before retrying.
const RETRY_AFTER: Duration = Duration::from_mins(1);

/// One command to the helper, sent after `delay`.
pub(super) struct Line {
    delay: Duration,
    text: String,
}

impl Line {
    /// `phase` is `d`own, `m`ove or `u`p, at screen pixels.
    pub(super) fn touch(phase: char, (x, y): (u32, u32), delay: Duration) -> Self {
        Self {
            delay,
            text: format!("{phase} {x} {y}"),
        }
    }

    pub(super) fn key(code: u16) -> Self {
        Self {
            delay: Duration::ZERO,
            text: format!("k {code}"),
        }
    }

    pub(super) fn text(text: &str) -> Self {
        Self {
            delay: Duration::ZERO,
            text: format!("t {}", hex::encode(text)),
        }
    }
}

struct Batch {
    lines: Vec<Line>,
    done: Option<oneshot::Sender<Result<(), String>>>,
}

struct Helper {
    commands: mpsc::UnboundedSender<Batch>,
    worker: JoinHandle<()>,
}

impl Drop for Helper {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

enum Slot {
    Running(Helper),
    Unavailable(Instant),
}

#[derive(Default)]
pub(super) struct Inputs(Mutex<BTreeMap<String, Slot>>);

impl Inputs {
    /// Send commands in order. With `confirm`, waits for the device to accept all of them.
    /// `None` when the device cannot run the helper; callers then use `input`.
    pub(super) async fn send(
        &self,
        driver: &Driver,
        serial: &str,
        lines: Vec<Line>,
        confirm: bool,
    ) -> Option<Result<(), String>> {
        let pending = {
            let mut helpers = self.0.lock().await;
            match helpers.get(serial) {
                Some(Slot::Running(helper))
                    if !helper.worker.is_finished() && !helper.commands.is_closed() => {}
                Some(Slot::Unavailable(since)) if since.elapsed() < RETRY_AFTER => return None,
                _ => {
                    let slot = match start(driver, serial).await {
                        Ok(helper) => Slot::Running(helper),
                        Err(_) => Slot::Unavailable(Instant::now()),
                    };
                    helpers.insert(serial.to_owned(), slot);
                }
            }
            let Some(Slot::Running(helper)) = helpers.get(serial) else {
                return None;
            };
            let (done, receipt) = if confirm {
                let (done, receipt) = oneshot::channel();
                (Some(done), Some(receipt))
            } else {
                (None, None)
            };
            if helper.commands.send(Batch { lines, done }).is_err() {
                helpers.remove(serial);
                return Some(Err("Device input closed.".into()));
            }
            receipt
        };
        Some(match pending {
            Some(receipt) => receipt
                .await
                .unwrap_or_else(|_| Err("Device input closed.".into())),
            None => Ok(()),
        })
    }

    pub(super) async fn close(&self, serial: &str) {
        self.0.lock().await.remove(serial);
    }
}

async fn start(driver: &Driver, serial: &str) -> Result<Helper, String> {
    let adb = driver.adb_program().await?.clone();
    // Only fixed commands and an app-generated file name reach the guest shell.
    let path = format!(
        "/data/local/tmp/dogcodes-input-{}.dex",
        uuid::Uuid::new_v4().simple()
    );
    let mut upload = driver.command(&adb);
    upload
        .args([
            "-s",
            serial,
            "shell",
            "-T",
            &format!("umask 077; cat > {path} && chmod 400 {path}"),
        ])
        .stdio(Pipe::Piped, Pipe::Null, Pipe::Null);
    let mut child = upload.spawn().map_err(|e| e.to_string())?;
    let mut stdin = child.stdin.take().ok_or("No input helper upload.")?;
    stdin.write_all(HELPER).await.map_err(|e| e.to_string())?;
    stdin.shutdown().await.map_err(|e| e.to_string())?;
    drop(stdin);
    let uploaded = tokio::time::timeout(START_TIMEOUT, child.wait())
        .await
        .map_err(|_| "Uploading the input helper timed out.")?
        .map_err(|e| e.to_string())?;
    if !uploaded.success() {
        return Err("Could not upload the input helper.".into());
    }
    // The helper deletes its file once loaded; the trap covers a failed start.
    let mut command = driver.command(&adb);
    command
        .args([
            "-s",
            serial,
            "shell",
            "-T",
            &format!(
                "trap 'rm -f {path}' EXIT; CLASSPATH={path} app_process /system/bin Input {path}"
            ),
        ])
        .stdio(Pipe::Piped, Pipe::Piped, Pipe::Null);
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let input = child.stdin.take().ok_or("No input helper input.")?;
    let mut output = BufReader::new(child.stdout.take().ok_or("No input helper output.")?);
    let mut ready = String::new();
    tokio::time::timeout(START_TIMEOUT, output.read_line(&mut ready))
        .await
        .map_err(|_| "The input helper did not start.")?
        .map_err(|e| e.to_string())?;
    if ready.trim_end() != "ready" {
        return Err("The input helper did not start.".into());
    }
    let (commands, batches) = mpsc::unbounded_channel();
    Ok(Helper {
        commands,
        worker: tokio::spawn(serve(child, input, output, batches)),
    })
}

async fn serve(
    mut child: OwnedChild,
    mut input: ProcessInput,
    mut output: BufReader<ProcessOutput>,
    mut batches: mpsc::UnboundedReceiver<Batch>,
) {
    loop {
        let batch = tokio::select! {
            batch = batches.recv() => batch,
            _ = child.wait() => None,
        };
        let Some(batch) = batch else { break };
        let result = play(&mut input, &mut output, batch.lines).await;
        let failed = matches!(result, Err(Failure::Closed(_)));
        if let Some(done) = batch.done {
            let _ = done.send(result.map_err(Failure::message));
        }
        if failed {
            break;
        }
    }
    batches.close();
    while let Ok(batch) = batches.try_recv() {
        if let Some(done) = batch.done {
            let _ = done.send(Err("Device input closed.".into()));
        }
    }
}

enum Failure {
    /// The device refused a command; the helper keeps running.
    Rejected(String),
    /// The helper or its connection is gone.
    Closed(String),
}

impl Failure {
    fn message(self) -> String {
        match self {
            Self::Rejected(message) | Self::Closed(message) => message,
        }
    }
}

async fn play(
    input: &mut ProcessInput,
    output: &mut BufReader<ProcessOutput>,
    lines: Vec<Line>,
) -> Result<(), Failure> {
    let closed = |error: std::io::Error| Failure::Closed(error.to_string());
    let count = lines.len();
    for line in lines {
        if !line.delay.is_zero() {
            tokio::time::sleep(line.delay).await;
        }
        input
            .write_all(format!("{}\n", line.text).as_bytes())
            .await
            .map_err(closed)?;
        input.flush().await.map_err(closed)?;
    }
    // Every command is answered, so replies never fall behind the next batch.
    let mut rejected = None;
    for _ in 0..count {
        let mut reply = String::new();
        let read = tokio::time::timeout(REPLY_TIMEOUT, output.read_line(&mut reply))
            .await
            .map_err(|_| Failure::Closed("The device did not answer its input.".into()))?
            .map_err(closed)?;
        if read == 0 {
            return Err(Failure::Closed("Device input closed.".into()));
        }
        if let Some(error) = reply.trim_end().strip_prefix("err ") {
            rejected.get_or_insert_with(|| error.to_owned());
        }
    }
    rejected.map_or(Ok(()), |error| Err(Failure::Rejected(error)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_commands_for_the_helper() {
        assert_eq!(Line::touch('d', (10, 20), Duration::ZERO).text, "d 10 20");
        assert_eq!(Line::key(4).text, "k 4");
        // Spaces and non-ASCII text survive the line protocol.
        assert_eq!(Line::text("a b").text, "t 612062");
        assert_eq!(Line::text("é").text, "t c3a9");
    }
}
