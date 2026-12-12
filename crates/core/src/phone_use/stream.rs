//! Cache decoded preview frames on the service side. A viewer only receives the
//! newest frame and unchanged screens don't repeatedly cross the app transport.
use super::{DeviceRef, Platform, driver::Driver};
use agent_runtime::{Pipe, ProcessStream};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::sync::OnceLock;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex as SyncMutex},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::{Mutex, watch},
    task::JoinHandle,
};

const IDLE: Duration = Duration::from_secs(5);
const MAX_JPEG: usize = 3 * 1024 * 1024;

pub(super) struct Frame {
    bytes: Vec<u8>,
    pub size: (u32, u32),
    captured: Instant,
    mime: &'static str,
    live: bool,
    version: OnceLock<String>,
    encoded: OnceLock<String>,
}

impl Frame {
    fn new(bytes: Vec<u8>, size: (u32, u32), mime: &'static str) -> Self {
        Self {
            bytes,
            size,
            mime,
            live: mime == "image/jpeg",
            captured: Instant::now(),
            version: OnceLock::new(),
            encoded: OnceLock::new(),
        }
    }

    pub(super) fn png(bytes: Vec<u8>) -> Result<Self, String> {
        let size = super::dimensions(&bytes)?;
        Ok(Self::new(bytes, size, "image/png"))
    }

    // Only encode frames a viewer actually consumes. Repeated polls and a
    // second viewer share the digest and encoded bytes of the latest frame.
    pub(super) fn response(&self, device: &DeviceRef, previous: Option<&str>) -> Value {
        let version = self
            .version
            .get_or_init(|| hex::encode(Sha256::digest(&self.bytes)));
        let image = (previous != Some(version.as_str()))
            .then(|| self.encoded.get_or_init(|| STANDARD.encode(&self.bytes)));
        json!({"image":image,"version":version,"width":self.size.0,"height":self.size.1,"device":device,"mimeType":self.mime,"live":self.live})
    }
}

type SharedFrame = watch::Sender<Option<Arc<Frame>>>;
type Receiver = watch::Receiver<Option<Arc<Frame>>>;

#[derive(Default)]
pub(super) struct Streams(Mutex<BTreeMap<DeviceRef, Worker>>);

struct Worker {
    seen: Arc<SyncMutex<Instant>>,
    latest: Receiver,
    process: JoinHandle<()>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.process.abort();
    }
}

impl Streams {
    async fn subscribe(&self, driver: &Arc<Driver>, device: &DeviceRef) -> Receiver {
        let mut workers = self.0.lock().await;
        let now = Instant::now();
        workers.retain(|_, worker| now.duration_since(*worker.seen.lock().unwrap()) < IDLE * 2);
        if let Some(worker) = workers.get(device) {
            let mut seen = worker.seen.lock().unwrap();
            // Back off if ffmpeg, the native input helper, or video capture is unavailable.
            if !worker.process.is_finished() || now.duration_since(*seen) < IDLE {
                if !worker.process.is_finished() {
                    *seen = now;
                }
                return worker.latest.clone();
            }
        }
        let seen = Arc::new(SyncMutex::new(now));
        let (output, latest) = watch::channel(None);
        let (pings, driver, reference) = (seen.clone(), driver.clone(), device.clone());
        let process = tokio::spawn(async move {
            let _ = run(&driver, &reference, &pings, &output).await;
        });
        workers.insert(
            device.clone(),
            Worker {
                seen,
                latest: latest.clone(),
                process,
            },
        );
        latest
    }

    pub(super) async fn frame(
        &self,
        driver: &Arc<Driver>,
        device: &DeviceRef,
    ) -> Result<Arc<Frame>, String> {
        let mut receiver = self.subscribe(driver, device).await;
        let local_emulator =
            device.platform == Platform::Android && !device.physical() && driver.target.is_local();
        let delay = if local_emulator {
            Duration::ZERO
        } else if device.physical() {
            Duration::from_millis(950)
        } else {
            Duration::from_millis(100)
        };
        choose_frame(&mut receiver, delay, async {
            if local_emulator
                && let Ok(Ok(frame)) =
                    tokio::time::timeout(Duration::from_secs(2), emulator_still(driver, device))
                        .await
            {
                return Ok(Arc::new(frame));
            }
            let bytes = if device.platform == Platform::Ios && !driver.target.is_local() {
                // Remote cleanup requires async commands. Let this bounded
                // screenshot finish removing its directory if video wins.
                let (driver, device) = (driver.clone(), device.clone());
                tokio::spawn(async move { driver.screenshot(&device).await })
                    .await
                    .map_err(|e| e.to_string())??
            } else {
                driver.screenshot(device).await?
            };
            Frame::png(bytes).map(Arc::new)
        })
        .await
    }

    pub(super) async fn reset(&self, device: &DeviceRef) {
        self.0.lock().await.remove(device);
    }
}

// A slow PNG must not block a newer JPEG. Once an encoder stops emitting
// (static screen), a screenshot reconciles its possibly delayed last frame.
async fn choose_frame(
    receiver: &mut Receiver,
    delay: Duration,
    screenshot: impl Future<Output = Result<Arc<Frame>, String>>,
) -> Result<Arc<Frame>, String> {
    let cold = receiver.borrow().is_none();
    let live = async {
        loop {
            if let Some(frame) = receiver.borrow_and_update().as_ref()
                && frame.captured.elapsed() < Duration::from_millis(500)
            {
                return Some(frame.clone());
            }
            receiver.changed().await.ok()?;
        }
    };
    tokio::pin!(live, screenshot);
    if cold && !delay.is_zero() {
        tokio::select! {
            next=&mut live=>return match next {Some(frame)=>Ok(frame),None=>screenshot.await},
            ()=tokio::time::sleep(delay)=>{}
        }
    }
    tokio::select! {
        biased;
        next=&mut live=>match next{ Some(frame)=>Ok(frame),None=>screenshot.await },
        result=&mut screenshot=>result,
    }
}

// Android screencap without -p returns little-endian dimensions and pixel
// format followed by optional dataspace and tightly packed pixels. Never
// forward raw screen data over SSH or to the UI.
fn rgba_capture(bytes: &[u8]) -> Option<((u32, u32), &[u8])> {
    let word = |offset| {
        Some(u32::from_le_bytes(
            bytes.get(offset..offset + 4)?.try_into().ok()?,
        ))
    };
    let size = (word(0)?, word(4)?);
    if !(1..=8192).contains(&size.0) || !(1..=8192).contains(&size.1) || !matches!(word(8)?, 1 | 2)
    {
        return None;
    }
    let length = (size.0 * size.1 * 4) as usize;
    let header = bytes.len().checked_sub(length)?;
    matches!(header, 12 | 16).then(|| (size, &bytes[header..]))
}

async fn emulator_still(driver: &Driver, device: &DeviceRef) -> Result<Frame, String> {
    let raw = driver
        .run(
            driver.adb_program().await?,
            &["-s", device.android_id()?, "exec-out", "screencap"],
        )
        .await?;
    let ((width, height), pixels) = rgba_capture(&raw).ok_or("Unsupported capture format.")?;
    let mut command = driver.command("ffmpeg");
    command
        .args([
            "-loglevel",
            "error",
            "-threads",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-s",
            &format!("{width}x{height}"),
            "-i",
            "pipe:0",
            "-frames:v",
            "1",
            "-q:v",
            "5",
            "-threads",
            "1",
            "-pix_fmt",
            "yuvj420p",
            "-f",
            "mjpeg",
            "pipe:1",
        ])
        .stdio(Pipe::Piped, Pipe::Piped, Pipe::Null);
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let mut input = child.stdin.take().ok_or("No still image encoder input.")?;
    let ((), output) = tokio::try_join!(
        async move {
            input.write_all(pixels).await?;
            input.shutdown().await
        },
        child.quick_retirement().wait_with_output(MAX_JPEG)
    )
    .map_err(|e| e.to_string())?;
    if !output.status.success() || jpeg_size(&output.stdout) != Some((width, height)) {
        return Err("JPEG encoding failed.".into());
    }
    let mut frame = Frame::new(output.stdout, (width, height), "image/jpeg");
    frame.live = false;
    Ok(frame)
}

async fn android_jpeg(
    driver: &Driver,
    serial: &str,
    seen: &SyncMutex<Instant>,
    latest: &SharedFrame,
) -> Result<(), String> {
    // Only fixed commands and an app-generated file name reach the guest shell.
    // Stream the same bundled helper through local or SSH adb, no APK install.
    let path = format!(
        "/data/local/tmp/dogcodes-{}.dex",
        uuid::Uuid::new_v4().simple()
    );
    let script = format!(
        "umask 077; trap 'rm -f {path}' EXIT; cat > {path} && chmod 400 {path} && CLASSPATH={path} app_process /system/bin Preview {path}"
    );
    let mut command = driver.command(driver.adb_program().await?);
    command.args(["-s", serial, "shell", "-T", &script]).stdio(
        Pipe::Piped,
        Pipe::Piped,
        Pipe::Null,
    );
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let mut stdin = child.stdin.take().ok_or("No preview helper input.")?;
    stdin
        .write_all(include_bytes!("android/preview.dex"))
        .await
        .map_err(|e| e.to_string())?;
    stdin.shutdown().await.map_err(|e| e.to_string())?;
    drop(stdin);
    read_jpeg(
        child.stdout.take().ok_or("No preview helper output.")?,
        seen,
        latest,
    )
    .await
}

async fn run(
    driver: &Driver,
    device: &DeviceRef,
    seen: &SyncMutex<Instant>,
    latest: &SharedFrame,
) -> Result<(), String> {
    match device.platform {
        Platform::Ios => {
            let id = device.ios_id()?;
            let port = driver.ios.preview_port(driver, id).await?;
            let mut command = driver.command("curl");
            command
                .args([
                    "--noproxy",
                    "*",
                    "-fsSN",
                    &format!("http://127.0.0.1:{port}/helper/{id}/stream.mjpeg"),
                ])
                .stdio(Pipe::Null, Pipe::Piped, Pipe::Null);
            let mut child = command.spawn().map_err(|e| e.to_string())?;
            let stdout = child.stdout.take().ok_or("No iOS preview stream.")?;
            read_jpeg(stdout, seen, latest).await
        }
        Platform::Android => {
            // Screenrecord supplies the encoder; ffmpeg makes its frames portable
            // across WKWebView and WebView2. Both children follow the viewer's lifetime.
            let program = driver.adb_program().await?;
            let serial = device.android_id()?;
            if device.physical() {
                let answer = driver
                    .run(
                        program,
                        &[
                            "-s",
                            serial,
                            "shell",
                            "command -v screenrecord || echo missing",
                        ],
                    )
                    .await?;
                if answer.trim_ascii() == b"missing" {
                    return android_jpeg(driver, serial, seen, latest).await;
                }
            }
            driver.run("ffmpeg", &["-version"]).await?;
            let ffmpeg_args = [
                "-loglevel",
                "error",
                "-flags",
                "low_delay",
                "-probesize",
                "32",
                "-analyzeduration",
                "1000",
                "-threads",
                "1",
                "-f",
                "h264",
                "-i",
                "pipe:0",
                "-vf",
                // Avoid the fps filter: it holds a frame until the next timestamp,
                // so a screen that stops scrolling can stay one frame behind.
                "format=yuvj420p",
                "-fps_mode",
                "passthrough",
                "-threads",
                "1",
                "-flush_packets",
                "1",
                "-q:v",
                "5",
                "-f",
                "image2pipe",
                "-c:v",
                "mjpeg",
                "pipe:1",
            ];
            if !driver.target.is_local() {
                // Keep the H.264 stream on the execution host. Only decoded preview frames cross SSH.
                let mut pipeline = driver.command("/bin/sh");
                pipeline.args(["-c", r#"adb=$1; serial=$2; shift 2; "$adb" -s "$serial" exec-out screenrecord --output-format=h264 - | ffmpeg "$@""#, "preview"])
                    .arg(program).arg(serial).args(ffmpeg_args).stdio(Pipe::Null, Pipe::Piped, Pipe::Null);
                let mut child = pipeline.spawn().map_err(|e| e.to_string())?;
                let frames = child
                    .stdout
                    .take()
                    .ok_or("No remote Android frame output.")?;
                return read_jpeg(frames, seen, latest).await;
            }
            let mut command = driver.command(program);
            command
                .args([
                    "-s",
                    serial,
                    "exec-out",
                    "screenrecord",
                    "--output-format=h264",
                    "-",
                ])
                .stdio(Pipe::Null, Pipe::Piped, Pipe::Null);
            let mut adb = command.spawn().map_err(|e| e.to_string())?;
            let mut decoder = driver.command("ffmpeg");
            decoder
                .args(ffmpeg_args)
                .stdio(Pipe::Piped, Pipe::Piped, Pipe::Null);
            let mut decoder = decoder.spawn().map_err(|e| e.to_string())?;
            let mut input = decoder.stdin.take().ok_or("No frame decoder input.")?;
            let mut screen = adb.stdout.take().ok_or("No Android screen output.")?;
            let frames = decoder.stdout.take().ok_or("No frame decoder output.")?;
            tokio::select! {
                result = read_jpeg(frames, seen, latest) => result,
                result = tokio::io::copy(&mut screen, &mut input) => result.map(|_| ()).map_err(|e| e.to_string()),
            }
        }
    }
}

async fn read_jpeg(
    mut stdout: ProcessStream,
    seen: &SyncMutex<Instant>,
    latest: &SharedFrame,
) -> Result<(), String> {
    let mut scanned = 2;
    let mut buffer = Vec::new();
    let mut chunk = [0; 16 * 1024];
    loop {
        if seen.lock().unwrap().elapsed() > IDLE {
            return Ok(());
        }
        // Static Android screens may emit nothing for minutes. Only a lack of
        // viewers should retire the decoder while the encoder is still alive.
        let Ok(read) = tokio::time::timeout(IDLE, stdout.read(&mut chunk)).await else {
            continue;
        };
        let count = read.map_err(|e| e.to_string())?;
        if count == 0 {
            return Ok(());
        }
        buffer.extend_from_slice(&chunk[..count]);
        loop {
            let Some(start) = marker(&buffer, 0xd8) else {
                let end = buffer.len().saturating_sub(1);
                buffer.drain(..end);
                break;
            };
            if start > 0 {
                buffer.drain(..start);
            }
            let Some(end) = marker(&buffer[scanned..], 0xd9) else {
                scanned = buffer.len().saturating_sub(1).max(2);
                if buffer.len() > MAX_JPEG {
                    return Err("Device frame exceeded its size limit.".into());
                }
                break;
            };
            let length = scanned + end + 2;
            if length > MAX_JPEG {
                return Err("Device frame exceeded its size limit.".into());
            }
            let bytes: Vec<_> = buffer.drain(..length).collect();
            scanned = 2;
            if let Some(size) = jpeg_size(&bytes) {
                latest.send_replace(Some(Arc::new(Frame::new(bytes, size, "image/jpeg"))));
            }
        }
    }
}

fn marker(bytes: &[u8], tag: u8) -> Option<usize> {
    bytes.windows(2).position(|pair| pair == [0xff, tag])
}

fn jpeg_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut offset = 2;
    while bytes.get(offset) == Some(&0xff) {
        let tag = *bytes.get(offset + 1)?;
        if tag == 0xff {
            offset += 1;
            continue;
        }
        if tag == 0xda || tag == 0xd9 {
            return None;
        }
        let length = u16::from_be_bytes(bytes.get(offset + 2..offset + 4)?.try_into().ok()?);
        if length < 2 {
            return None;
        }
        if matches!(tag, 0xc0..=0xc3) && length >= 7 {
            let height = u16::from_be_bytes(bytes.get(offset + 5..offset + 7)?.try_into().ok()?);
            let width = u16::from_be_bytes(bytes.get(offset + 7..offset + 9)?.try_into().ok()?);
            return (width > 0 && height > 0).then_some((width.into(), height.into()));
        }
        offset += 2 + usize::from(length);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn raw_capture_checks_format_and_payload_length() {
        for header in [12, 16] {
            let mut bytes = vec![0; header + 8];
            bytes[0] = 2;
            bytes[4] = 1;
            bytes[8] = 1;
            assert_eq!(rgba_capture(&bytes), Some(((2, 1), &bytes[header..])));
            bytes[8] = 3;
            assert!(rgba_capture(&bytes).is_none());
            bytes[8] = 2;
            bytes.pop();
            assert!(rgba_capture(&bytes).is_none());
        }
        assert!(rgba_capture(&[]).is_none());
    }

    #[tokio::test]
    async fn live_frame_preempts_slow_capture_and_closed_stream_falls_back() {
        let mut stale = Frame::new(vec![0], (1, 1), "image/jpeg");
        stale.captured -= Duration::from_secs(1);
        let (tx, mut rx) = watch::channel(Some(Arc::new(stale)));
        let fresh = Arc::new(Frame::new(vec![1], (1, 1), "image/jpeg"));
        let capture = async {
            tx.send_replace(Some(fresh.clone()));
            std::future::pending().await
        };
        let next = tokio::time::timeout(
            Duration::from_secs(1),
            choose_frame(&mut rx, Duration::ZERO, capture),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(Arc::ptr_eq(&next, &fresh));
        let cached = choose_frame(&mut rx, Duration::ZERO, async {
            panic!("unexpected capture")
        })
        .await
        .unwrap();
        assert!(Arc::ptr_eq(&cached, &fresh));
        tx.send_replace(None);
        drop(tx);
        let fallback = choose_frame(&mut rx, IDLE, async { Ok(fresh.clone()) })
            .await
            .unwrap();
        assert!(Arc::ptr_eq(&fallback, &fresh));
    }

    #[test]
    fn extracts_size_from_a_jpeg_frame() {
        let frame = [
            0xff, 0xd8, 0xff, 0xc0, 0, 8, 8, 0x09, 0x60, 0x04, 0x38, 3, 0xff, 0xd9,
        ];
        assert_eq!(jpeg_size(&frame), Some((1080, 2400)));
        assert_eq!(jpeg_size(&frame[..9]), None);
        assert_eq!(marker(&frame[2..], 0xd9), Some(10));
    }
}
