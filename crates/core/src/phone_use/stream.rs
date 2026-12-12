//! Cache decoded preview frames on the service side. A viewer only receives the
//! newest frame and unchanged screens don't repeatedly cross the app transport.
use super::{DeviceRef, Platform, driver::Driver};
use agent_runtime::{Pipe, ProcessStream};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex as SyncMutex},
    time::{Duration, Instant},
};
use tokio::{io::AsyncReadExt, sync::Mutex, task::JoinHandle};

const IDLE: Duration = Duration::from_secs(5);
const MAX_JPEG: usize = 3 * 1024 * 1024;

#[derive(Clone)]
pub(super) struct Frame {
    pub bytes: Arc<Vec<u8>>,
    pub size: (u32, u32),
}

#[derive(Default)]
pub(super) struct Streams(Mutex<BTreeMap<DeviceRef, Worker>>);

struct Worker {
    seen: Arc<SyncMutex<Instant>>,
    latest: Arc<SyncMutex<Option<(Instant, Frame)>>>,
    process: JoinHandle<()>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.process.abort();
    }
}

impl Streams {
    pub(super) async fn frame(&self, driver: &Arc<Driver>, device: &DeviceRef) -> Option<Frame> {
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
                return worker
                    .latest
                    .lock()
                    .unwrap()
                    .as_ref()
                    .filter(|(at, _)| now.duration_since(*at) < Duration::from_secs(2))
                    .map(|(_, frame)| frame.clone());
            }
        }
        let seen = Arc::new(SyncMutex::new(now));
        let latest = Arc::new(SyncMutex::new(None));
        let (pings, output, driver, reference) =
            (seen.clone(), latest.clone(), driver.clone(), device.clone());
        let process = tokio::spawn(async move {
            let _ = run(&driver, &reference, &pings, &output).await;
        });
        workers.insert(
            device.clone(),
            Worker {
                seen,
                latest,
                process,
            },
        );
        None
    }

    pub(super) async fn reset(&self, device: &DeviceRef) {
        self.0.lock().await.remove(device);
    }
}

type SharedFrame = SyncMutex<Option<(Instant, Frame)>>;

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
            driver.run("ffmpeg", &["-version"]).await?;
            let ffmpeg_args = [
                "-loglevel",
                "error",
                "-flags",
                "low_delay",
                "-probesize",
                "32768",
                "-analyzeduration",
                "1000",
                "-f",
                "h264",
                "-i",
                "pipe:0",
                "-vf",
                "fps=12,format=yuvj420p",
                "-q:v",
                "5",
                "-f",
                "image2pipe",
                "-c:v",
                "mjpeg",
                "pipe:1",
            ];
            let program = driver.adb_program().await?;
            let serial = device.android_id()?;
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
    let mut buffer = Vec::new();
    let mut chunk = [0; 16 * 1024];
    loop {
        if seen.lock().unwrap().elapsed() > IDLE {
            return Ok(());
        }
        let count = tokio::time::timeout(IDLE, stdout.read(&mut chunk))
            .await
            .map_err(|_| "Device preview went idle.")?
            .map_err(|e| e.to_string())?;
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
            let Some(end) = marker(&buffer[2..], 0xd9) else {
                if buffer.len() > MAX_JPEG {
                    return Err("Device frame exceeded its size limit.".into());
                }
                break;
            };
            let bytes: Vec<_> = buffer.drain(..end + 4).collect();
            if let Some(size) = jpeg_size(&bytes) {
                *latest.lock().unwrap() = Some((
                    Instant::now(),
                    Frame {
                        bytes: Arc::new(bytes),
                        size,
                    },
                ));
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
    fn extracts_size_from_a_jpeg_frame() {
        let frame = [
            0xff, 0xd8, 0xff, 0xc0, 0, 8, 8, 0x09, 0x60, 0x04, 0x38, 3, 0xff, 0xd9,
        ];
        assert_eq!(jpeg_size(&frame), Some((1080, 2400)));
        assert_eq!(jpeg_size(&frame[..9]), None);
        assert_eq!(marker(&frame[2..], 0xd9), Some(10));
    }
}
