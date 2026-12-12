//! H.264 preview packets for the device panel, decoded by the viewer with `WebCodecs`.
//!
//! Every packet is a tag byte and its payload:
//! - [`DESCRIPTION`]: an `avcC` decoder configuration record; the next packet is a key frame.
//! - [`KEY`] / [`DELTA`]: one access unit of length-prefixed (AVCC) NAL units.
//!
//! iOS reads the simulator helper's own AVCC stream. Android reads `screenrecord`'s
//! Annex-B output, which needs no decoder on the device host, and frames it here.
//! Phones without `screenrecord` can stream length-delimited `MediaCodec` samples.
//! The JPEG preview in `stream` remains for viewers and devices without H.264.
use super::{DeviceRef, Platform, driver::Driver};
use agent_runtime::{Pipe, ProcessStream};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex as StdMutex, PoisonError},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::{mpsc, watch},
};

pub(super) const DESCRIPTION: u8 = 1;
pub(super) const KEY: u8 = 2;
pub(super) const DELTA: u8 = 3;
const MAX_PACKET: usize = 8 * 1024 * 1024;
/// `screenrecord` writes each encoded frame at once. A pause this long ends the
/// frame in flight, so a screen that stops changing does not stay one frame behind.
const FRAME_GAP: Duration = Duration::from_millis(6);
/// A capture that produces nothing this soon after starting is not available.
const FIRST_FRAME: Duration = Duration::from_secs(10);
use super::quality::Quality;

pub(super) type Packets = mpsc::Receiver<Result<Vec<u8>, String>>;

/// Encoded sizes and restart requests of the running video previews.
#[derive(Default)]
pub(super) struct Videos(StdMutex<BTreeMap<DeviceRef, Preview>>);

struct Preview {
    size: Option<(u32, u32)>,
    restarts: watch::Sender<u64>,
    viewers: usize,
}

impl Videos {
    pub(super) fn size(&self, device: &DeviceRef) -> Option<(u32, u32)> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(device)
            .and_then(|preview| preview.size)
    }

    /// Restart captures whose geometry changed, such as after a rotation.
    pub(super) fn restart(&self, device: &DeviceRef) {
        if let Some(preview) = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(device)
        {
            preview.size = None;
            preview.restarts.send_modify(|count| *count += 1);
        }
    }

    fn subscribe(&self, device: &DeviceRef) -> watch::Receiver<u64> {
        let mut active = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let preview = active.entry(device.clone()).or_insert_with(|| Preview {
            size: None,
            restarts: watch::channel(0).0,
            viewers: 0,
        });
        preview.viewers += 1;
        preview.restarts.subscribe()
    }

    fn record(&self, device: &DeviceRef, size: Option<(u32, u32)>) {
        if let Some(preview) = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(device)
        {
            preview.size = size;
        }
    }

    // A replacement subscription can start before the previous one exits.
    fn unsubscribe(&self, device: &DeviceRef) {
        let mut active = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(preview) = active.get_mut(device) {
            preview.viewers -= 1;
            if preview.viewers == 0 {
                active.remove(device);
            }
        }
    }
}

/// Start a preview. It ends when the receiver is dropped or the capture fails.
pub(super) fn start(driver: Arc<Driver>, device: DeviceRef) -> Packets {
    let (sender, packets) = mpsc::channel(8);
    tokio::spawn(async move {
        let restarts = driver.videos.subscribe(&device);
        let capture = async {
            let mut quality = driver.link.current(&driver).await;
            loop {
                let output = Output {
                    driver: &driver,
                    device: &device,
                    sender: &sender,
                    quality,
                };
                let next = async {
                    loop {
                        tokio::time::sleep(Duration::from_secs(12)).await;
                        let new = driver.link.current(&driver).await;
                        if new != quality {
                            return new;
                        }
                    }
                };
                let stream = async {
                    match device.platform {
                        Platform::Ios => ios(&output, restarts.clone()).await,
                        Platform::Android => android(&output, restarts.clone()).await,
                    }
                };
                tokio::select! {
                    result = stream => return result,
                    new = next, if quality != Quality::Local => quality = new,
                }
            }
        };
        // A static display may never send another packet after unsubscribe.
        let result = tokio::select! {
            () = sender.closed() => Ok(()),
            result = capture => result,
        };
        driver.videos.unsubscribe(&device);
        if let Err(error) = result {
            let _ = sender.send(Err(error)).await;
        }
    });
    packets
}

struct Output<'a> {
    quality: Quality,
    driver: &'a Driver,
    device: &'a DeviceRef,
    sender: &'a mpsc::Sender<Result<Vec<u8>, String>>,
}

/// Sending fails only once the viewer is gone, which ends the preview quietly.
struct Closed;

impl Output<'_> {
    async fn send(&self, tag: u8, payload: &[u8]) -> Result<(), Closed> {
        let mut packet = Vec::with_capacity(payload.len() + 1);
        packet.push(tag);
        packet.extend_from_slice(payload);
        self.sender.send(Ok(packet)).await.map_err(|_| Closed)
    }
}

async fn ios(output: &Output<'_>, mut restarts: watch::Receiver<u64>) -> Result<(), String> {
    let driver = output.driver;
    let id = output.device.ios_id()?;
    loop {
        let port = driver.ios.video_port(driver, id, output.quality).await?;
        // The helper starts capturing for an MJPEG viewer; its AVCC stream alone may not.
        let prime = prime_ios(driver, port, id);
        let mut command = driver.command("curl");
        command
            .args([
                "--noproxy",
                "*",
                "-fsSN",
                &format!("http://127.0.0.1:{port}/helper/{id}/stream.avcc"),
            ])
            .stdio(Pipe::Null, Pipe::Piped, Pipe::Null);
        let mut child = command.spawn().map_err(|e| e.to_string())?;
        let stdout = child.stdout.take().ok_or("No iOS video stream.")?;
        restarts.borrow_and_update();
        tokio::select! {
            result = async {
                let video = read_avcc(stdout, output);
                tokio::pin!(video);
                tokio::select! {
                    () = prime => video.await,
                    result = &mut video => result,
                }
            } => return match result {
                Ok(()) | Err(Failure::Closed) => Ok(()),
                Err(Failure::Capture(error)) => Err(error),
            },
            changed = restarts.changed() => if changed.is_err() { return Ok(()) },
        }
    }
}

async fn prime_ios(driver: &Driver, port: u16, id: &str) {
    let mut command = driver.command("curl");
    command
        .args([
            "--noproxy",
            "*",
            "-fsSN",
            "--max-time",
            "2",
            &format!("http://127.0.0.1:{port}/helper/{id}/stream.mjpeg"),
        ])
        .stdio(Pipe::Null, Pipe::Piped, Pipe::Null);
    let Ok(mut child) = command.spawn() else {
        return;
    };
    if let Some(mut stdout) = child.stdout.take() {
        let mut first = [0; 1];
        let _ = tokio::time::timeout(Duration::from_secs(2), stdout.read(&mut first)).await;
    }
}

enum Failure {
    Closed,
    Capture(String),
}

impl From<Closed> for Failure {
    fn from(_: Closed) -> Self {
        Self::Closed
    }
}

/// serve-sim frames: a big-endian length, then a tag byte and its payload.
async fn read_avcc(mut stream: ProcessStream, output: &Output<'_>) -> Result<(), Failure> {
    let capture = |error: std::io::Error| Failure::Capture(error.to_string());
    let mut received = false;
    loop {
        let mut length = [0; 4];
        let first = if received {
            stream.read_exact(&mut length).await.map(|_| ())
        } else {
            tokio::time::timeout(FIRST_FRAME, stream.read_exact(&mut length))
                .await
                .map_err(|_| Failure::Capture("The simulator sent no video.".into()))?
                .map(|_| ())
        };
        if let Err(error) = first {
            return if error.kind() == std::io::ErrorKind::UnexpectedEof && received {
                Err(Failure::Capture("The simulator video ended.".into()))
            } else {
                Err(capture(error))
            };
        }
        let length = u32::from_be_bytes(length) as usize;
        if length > MAX_PACKET {
            return Err(Failure::Capture(
                "A video frame exceeded its size limit.".into(),
            ));
        }
        let mut frame = vec![0; length];
        stream.read_exact(&mut frame).await.map_err(capture)?;
        received = true;
        if let Some((&tag, payload)) = frame.split_first()
            && matches!(tag, DESCRIPTION | KEY | DELTA)
        {
            if tag == DESCRIPTION {
                output
                    .driver
                    .videos
                    .record(output.device, avcc_dimensions(payload));
            }
            output.send(tag, payload).await?;
        }
    }
}

async fn android(output: &Output<'_>, mut restarts: watch::Receiver<u64>) -> Result<(), String> {
    let driver = output.driver;
    let serial = output.device.android_id()?;
    let program = driver.adb_program().await?.clone();
    if output.quality != Quality::Local
        && codec_video(output, serial, restarts.clone()).await.is_ok()
    {
        return Ok(());
    }
    if output.device.physical() && output.quality == Quality::Local {
        let check = driver
            .run(
                &program,
                &[
                    "-s",
                    serial,
                    "shell",
                    "command -v screenrecord || echo missing",
                ],
            )
            .await?;
        if check.trim_ascii() == b"missing" {
            return codec_video(output, serial, restarts).await;
        }
    }
    loop {
        let mut command = driver.command(&program);
        command
            .args([
                "-s",
                serial,
                "exec-out",
                "screenrecord",
                "--output-format=h264",
                "--bit-rate",
                output.quality.settings().0,
                "-",
            ])
            .stdio(Pipe::Null, Pipe::Piped, Pipe::Null);
        let mut child = command.spawn().map_err(|e| e.to_string())?;
        let stdout = child.stdout.take().ok_or("No Android video stream.")?;
        restarts.borrow_and_update();
        let mut framer = Framer::default();
        let result = tokio::select! {
            result = read_annexb(stdout, &mut framer, output) => result,
            changed = restarts.changed() => {
                if changed.is_err() { return Ok(()) }
                continue;
            }
        };
        match result {
            Err(Failure::Closed) => return Ok(()),
            // screenrecord stops after its time limit; a corrupt frame needs a new key frame.
            Ok(()) | Err(Failure::Capture(_)) if framer.frames > 0 => {}
            _ if output.device.physical() && output.quality == Quality::Local => {
                drop(child);
                return codec_video(output, serial, restarts).await;
            }
            Ok(()) => return Err("Screen recording is unavailable on this device.".into()),
            Err(Failure::Capture(error)) => return Err(error),
        }
    }
}

// The phone mirrors its display directly onto an AVC encoder surface.
// Preserve the device's logical coordinates even if the encoder scales the image.
async fn codec_video(
    output: &Output<'_>,
    serial: &str,
    mut restarts: watch::Receiver<u64>,
) -> Result<(), String> {
    let driver = output.driver;
    loop {
        restarts.borrow_and_update();
        let path = format!(
            "/data/local/tmp/dogcodes-{}.dex",
            uuid::Uuid::new_v4().simple()
        );
        let (rate, fps, edge) = output.quality.settings();
        let script = format!(
            "umask 077; trap 'rm -f {path}' EXIT; cat > {path} && chmod 400 {path} && CLASSPATH={path} app_process /system/bin Video {path} {rate} {fps} {edge}"
        );
        let mut command = driver.command(driver.adb_program().await?);
        command.args(["-s", serial, "shell", "-T", &script]).stdio(
            Pipe::Piped,
            Pipe::Piped,
            Pipe::Null,
        );
        let mut child = command.spawn().map_err(|e| e.to_string())?;
        let mut input = child.stdin.take().ok_or("No video helper input.")?;
        input
            .write_all(include_bytes!("android/video.dex"))
            .await
            .map_err(|e| e.to_string())?;
        input.shutdown().await.map_err(|e| e.to_string())?;
        drop(input);
        let stream = child.stdout.take().ok_or("No video helper output.")?;
        tokio::select! {
            result = read_codec(stream, output) => return result,
            changed = restarts.changed() => if changed.is_err() { return Ok(()) },
        }
    }
}

async fn codec_sample(
    stream: &mut (impl tokio::io::AsyncRead + Unpin),
) -> Result<Option<((u32, u32), Vec<u8>)>, String> {
    let error = |e: std::io::Error| e.to_string();
    let length = stream.read_u32().await.map_err(error)? as usize;
    if length == 0 {
        return Ok(None);
    }
    if length > MAX_PACKET {
        return Err("Video sample too large.".into());
    }
    let width = stream.read_u32().await.map_err(error)?;
    let height = stream.read_u32().await.map_err(error)?;
    if !(1..=16384).contains(&width) || !(1..=16384).contains(&height) {
        return Err("Invalid Android display size.".into());
    }
    let mut bytes = vec![0; length];
    stream.read_exact(&mut bytes).await.map_err(error)?;
    Ok(Some(((width, height), bytes)))
}

async fn read_codec(
    mut stream: impl tokio::io::AsyncRead + Unpin,
    output: &Output<'_>,
) -> Result<(), String> {
    let mut framer = Framer::default();
    let mut splitter = Splitter::default();
    loop {
        let Some((screen, sample)) = tokio::time::timeout(FIRST_FRAME, codec_sample(&mut stream))
            .await
            .map_err(|_| "Android video timed out.")??
        else {
            continue;
        };
        if framer.screen != Some(screen) {
            framer = Framer {
                screen: Some(screen),
                ..Framer::default()
            };
        }
        let nals = splitter.push(&sample)?;
        for nal in nals.into_iter().chain(splitter.finish()) {
            if framer.push(&nal, output).await.is_err() {
                return Ok(());
            }
        }
        if framer.flush(output).await.is_err() {
            return Ok(());
        }
    }
}

async fn read_annexb(
    mut stream: ProcessStream,
    framer: &mut Framer,
    output: &Output<'_>,
) -> Result<(), Failure> {
    let mut splitter = Splitter::default();
    let mut chunk = vec![0; 64 * 1024];
    loop {
        let read = if splitter.pending() {
            if let Ok(read) = tokio::time::timeout(FRAME_GAP, stream.read(&mut chunk)).await {
                read
            } else {
                // The encoder paused: the NAL unit in flight is complete.
                if let Some(nal) = splitter.finish() {
                    framer.push(&nal, output).await?;
                }
                framer.flush(output).await?;
                continue;
            }
        } else if framer.frames == 0 {
            tokio::time::timeout(FIRST_FRAME, stream.read(&mut chunk))
                .await
                .map_err(|_| Failure::Capture("The device sent no video.".into()))?
        } else {
            stream.read(&mut chunk).await
        };
        let count = read.map_err(|e| Failure::Capture(e.to_string()))?;
        if count == 0 {
            if let Some(nal) = splitter.finish() {
                framer.push(&nal, output).await?;
            }
            framer.flush(output).await?;
            return Ok(());
        }
        let nals = splitter
            .push(&chunk[..count])
            .map_err(|error| Failure::Capture(error.into()))?;
        for nal in nals {
            framer.push(&nal, output).await?;
        }
    }
}

/// Splits an Annex-B byte stream into NAL units at its start codes.
#[derive(Default)]
struct Splitter {
    buffer: Vec<u8>,
    /// Where the payload of the NAL unit in flight starts.
    start: Option<usize>,
    scanned: usize,
}

impl Splitter {
    fn pending(&self) -> bool {
        self.start.is_some_and(|start| self.buffer.len() > start)
    }

    fn push(&mut self, data: &[u8]) -> Result<Vec<Vec<u8>>, &'static str> {
        self.buffer.extend_from_slice(data);
        let mut nals = Vec::new();
        let mut index = self.scanned;
        while index + 3 <= self.buffer.len() {
            if self.buffer[index..index + 3] != [0, 0, 1] {
                index += 1;
                continue;
            }
            match self.start {
                Some(start) => {
                    if let Some(nal) = trimmed(&self.buffer[start..index]) {
                        nals.push(nal.to_vec());
                    }
                }
                // Bytes before the first start code can only be its leading zero.
                None if self.buffer[..index].iter().any(|&byte| byte != 0) => {
                    return Err("The video stream lost its framing.");
                }
                None => {}
            }
            self.start = Some(index + 3);
            index += 3;
        }
        self.scanned = index;
        let keep = self.start.unwrap_or(self.scanned).min(self.scanned);
        if self.start.is_none() && self.buffer[..keep].iter().any(|&byte| byte != 0) {
            return Err("The video stream lost its framing.");
        }
        self.buffer.drain(..keep);
        self.scanned -= keep;
        self.start = self.start.map(|start| start - keep);
        if self.buffer.len() > MAX_PACKET {
            return Err("A video frame exceeded its size limit.");
        }
        Ok(nals)
    }

    /// The NAL unit in flight, once the stream shows it is complete.
    fn finish(&mut self) -> Option<Vec<u8>> {
        let start = self.start.take()?;
        let nal = trimmed(&self.buffer[start..]).map(<[u8]>::to_vec);
        self.buffer.clear();
        self.scanned = 0;
        nal
    }
}

/// A NAL unit never ends in a zero byte; those belong to the next 4-byte start code.
fn trimmed(nal: &[u8]) -> Option<&[u8]> {
    let end = nal.iter().rposition(|&byte| byte != 0)? + 1;
    Some(&nal[..end])
}

/// Groups NAL units into access units and emits them with their decoder configuration.
#[derive(Default)]
struct Framer {
    screen: Option<(u32, u32)>,
    sps: Option<Vec<u8>>,
    pps: Option<Vec<u8>>,
    described: Option<Vec<u8>>,
    unit: Vec<u8>,
    slices: bool,
    key: bool,
    frames: u64,
}

impl Framer {
    async fn push(&mut self, nal: &[u8], output: &Output<'_>) -> Result<(), Closed> {
        let Some(&header) = nal.first() else {
            return Ok(());
        };
        match header & 0x1f {
            kind @ (1 | 5) => {
                // A slice that starts at macroblock 0 begins a new picture.
                let first = nal.get(1).is_some_and(|byte| byte & 0x80 != 0);
                if first {
                    self.flush(output).await?;
                }
                self.unit
                    .extend_from_slice(&u32::try_from(nal.len()).unwrap_or(0).to_be_bytes());
                self.unit.extend_from_slice(nal);
                self.slices = true;
                self.key |= kind == 5;
            }
            7 => {
                self.flush(output).await?;
                self.sps = Some(nal.to_vec());
            }
            8 => {
                self.flush(output).await?;
                self.pps = Some(nal.to_vec());
            }
            // Access unit delimiters and other units before a picture end the previous one.
            9 | 6 => self.flush(output).await?,
            _ => {}
        }
        Ok(())
    }

    async fn flush(&mut self, output: &Output<'_>) -> Result<(), Closed> {
        if !self.slices {
            return Ok(());
        }
        let unit = std::mem::take(&mut self.unit);
        let key = std::mem::take(&mut self.key);
        self.slices = false;
        if key
            && let (Some(sps), Some(pps)) = (&self.sps, &self.pps)
            && let Some(description) = avcc_description(sps, pps)
            && self.described.as_ref() != Some(&description)
        {
            output.driver.videos.record(
                output.device,
                self.screen.or_else(|| avcc_dimensions(&description)),
            );
            output.send(DESCRIPTION, &description).await?;
            self.described = Some(description);
        }
        // A viewer cannot decode pictures before its first configuration.
        if self.described.is_none() {
            return Ok(());
        }
        self.frames += 1;
        output.send(if key { KEY } else { DELTA }, &unit).await
    }
}

fn avcc_description(sps: &[u8], pps: &[u8]) -> Option<Vec<u8>> {
    if sps.len() < 4 {
        return None;
    }
    let mut record = vec![1, sps[1], sps[2], sps[3], 0xff, 0xe1];
    record.extend_from_slice(&u16::try_from(sps.len()).ok()?.to_be_bytes());
    record.extend_from_slice(sps);
    record.push(1);
    record.extend_from_slice(&u16::try_from(pps.len()).ok()?.to_be_bytes());
    record.extend_from_slice(pps);
    Some(record)
}

/// Picture size from the first SPS of an `avcC` record.
fn avcc_dimensions(record: &[u8]) -> Option<(u32, u32)> {
    if record.len() < 8 || record[5].trailing_zeros() >= 5 {
        return None;
    }
    let length = usize::from(u16::from_be_bytes([record[6], record[7]]));
    sps_dimensions(record.get(8..8 + length)?)
}

struct Bits {
    bytes: Vec<u8>,
    position: usize,
}

impl Bits {
    fn bit(&mut self) -> Option<u32> {
        let byte = *self.bytes.get(self.position / 8)?;
        let bit = (byte >> (7 - self.position % 8)) & 1;
        self.position += 1;
        Some(u32::from(bit))
    }

    fn bits(&mut self, count: u32) -> Option<u32> {
        (0..count).try_fold(0, |value, _| Some(value << 1 | self.bit()?))
    }

    fn unsigned(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.bit()? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        Some((1 << zeros) - 1 + self.bits(zeros)?)
    }

    fn signed(&mut self) -> Option<i64> {
        let value = i64::from(self.unsigned()?);
        Some(if value % 2 == 1 {
            (value + 1) / 2
        } else {
            -value / 2
        })
    }
}

fn sps_dimensions(sps: &[u8]) -> Option<(u32, u32)> {
    // Remove emulation prevention bytes (00 00 03).
    let mut bytes = Vec::with_capacity(sps.len());
    let mut zeros = 0;
    for &byte in sps.get(1..)? {
        if zeros >= 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        bytes.push(byte);
    }
    let mut bits = Bits { bytes, position: 0 };
    let profile = bits.bits(8)?;
    bits.bits(16)?;
    bits.unsigned()?;
    let mut chroma = 1;
    if matches!(
        profile,
        100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138 | 139 | 134 | 135
    ) {
        chroma = bits.unsigned()?;
        if chroma == 3 {
            bits.bit()?;
        }
        bits.unsigned()?;
        bits.unsigned()?;
        bits.bit()?;
        if bits.bit()? == 1 {
            for list in 0..if chroma == 3 { 12 } else { 8 } {
                if bits.bit()? == 1 {
                    let size = if list < 6 { 16 } else { 64 };
                    let (mut last, mut next) = (8_i64, 8_i64);
                    for _ in 0..size {
                        if next != 0 {
                            next = (last + bits.signed()? + 256) % 256;
                        }
                        if next != 0 {
                            last = next;
                        }
                    }
                }
            }
        }
    }
    bits.unsigned()?;
    match bits.unsigned()? {
        0 => {
            bits.unsigned()?;
        }
        1 => {
            bits.bit()?;
            bits.signed()?;
            bits.signed()?;
            for _ in 0..bits.unsigned()? {
                bits.signed()?;
            }
        }
        _ => {}
    }
    bits.unsigned()?;
    bits.bit()?;
    let width_units = bits.unsigned()? + 1;
    let height_units = bits.unsigned()? + 1;
    let frame_only = bits.bit()?;
    if frame_only == 0 {
        bits.bit()?;
    }
    bits.bit()?;
    let (mut left, mut right, mut top, mut bottom) = (0, 0, 0, 0);
    if bits.bit()? == 1 {
        left = bits.unsigned()?;
        right = bits.unsigned()?;
        top = bits.unsigned()?;
        bottom = bits.unsigned()?;
    }
    let (unit_x, unit_y) = match chroma {
        1 => (2, 2 * (2 - frame_only)),
        2 => (2, 2 - frame_only),
        _ => (1, 2 - frame_only),
    };
    let width = width_units
        .checked_mul(16)?
        .checked_sub(left.checked_add(right)?.checked_mul(unit_x)?)?;
    let height = height_units
        .checked_mul(16 * (2 - frame_only))?
        .checked_sub(top.checked_add(bottom)?.checked_mul(unit_y)?)?;
    (width > 0 && height > 0).then_some((width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacing_a_viewer_retains_touch_coordinates_until_rotation() {
        let videos = Videos::default();
        let device = DeviceRef {
            platform: Platform::Android,
            id: "emulator-5554".into(),
        };
        let old = videos.subscribe(&device);
        let current = videos.subscribe(&device);
        videos.record(&device, Some((1080, 2400)));
        drop(old);
        videos.unsubscribe(&device);
        assert_eq!(videos.size(&device), Some((1080, 2400)));
        videos.restart(&device);
        assert!(current.has_changed().unwrap());
        assert_eq!(videos.size(&device), None);
        videos.unsubscribe(&device);
        assert!(current.has_changed().is_err());
    }

    // The SPS an Android 17 emulator's screenrecord sends for its 1080x2400 screen.
    const SPS: [u8; 19] = [
        0x67, 0x42, 0xc0, 0x32, 0x8d, 0x68, 0x04, 0x40, 0x12, 0xde, 0x5e, 0x42, 0x02, 0x02, 0x02,
        0x0f, 0x08, 0x84, 0x6a,
    ];

    #[test]
    fn splits_annexb_across_reads_and_keeps_the_unit_in_flight() {
        let mut splitter = Splitter::default();
        assert!(splitter.push(&[0, 0, 0, 1, 0x67, 1, 2]).unwrap().is_empty());
        assert!(splitter.pending());
        let nals = splitter.push(&[0, 0, 0]).unwrap();
        assert!(nals.is_empty());
        let nals = splitter.push(&[1, 0x68, 3, 0, 0, 1, 0x65, 4]).unwrap();
        assert_eq!(nals, vec![vec![0x67, 1, 2], vec![0x68, 3]]);
        assert_eq!(splitter.finish(), Some(vec![0x65, 4]));
        assert!(!splitter.pending());
        // After a pause the stream must resume at a start code.
        assert!(splitter.push(&[0, 0, 1, 0x41, 5]).is_ok());
        let mut broken = Splitter::default();
        assert!(broken.push(&[7, 0, 0, 1, 0x41]).is_err());
    }

    #[tokio::test]
    async fn codec_samples_keep_display_coordinates_and_packet_boundaries() {
        let driver = Driver::new(agent_runtime::local_target());
        let device = DeviceRef {
            platform: Platform::Android,
            id: "phone".into(),
        };
        let _watch = driver.videos.subscribe(&device);
        let (sender, mut packets) = mpsc::channel(8);
        let output = Output {
            quality: Quality::Local,
            driver: &driver,
            device: &device,
            sender: &sender,
        };
        let mut data = Vec::new();
        let config = [&[0, 0, 0, 1][..], &SPS, &[0, 0, 1, 0x68, 0xce, 0x06, 0xe2]].concat();
        for sample in [
            config.as_slice(),
            &[0, 0, 0, 1, 0x65, 0x80],
            &[0, 0, 1, 0x41, 0x80],
        ] {
            data.extend_from_slice(&0_u32.to_be_bytes()); // heartbeat
            data.extend_from_slice(&u32::try_from(sample.len()).unwrap().to_be_bytes());
            data.extend_from_slice(&1020_u32.to_be_bytes());
            data.extend_from_slice(&2250_u32.to_be_bytes());
            data.extend_from_slice(sample);
        }
        assert!(read_codec(&data[..], &output).await.is_err()); // EOF
        for tag in [DESCRIPTION, KEY, DELTA] {
            assert_eq!(packets.try_recv().unwrap().unwrap()[0], tag);
        }
        assert_eq!(driver.videos.size(&device), Some((1020, 2250)));
        assert!(codec_sample(&mut &[0xff; 4][..]).await.is_err());
        let mut truncated = &data[..data.len() - 1];
        for _ in 0..5 {
            codec_sample(&mut truncated).await.unwrap();
        }
        assert!(codec_sample(&mut truncated).await.is_err());
    }

    #[test]
    fn builds_a_description_and_reads_the_picture_size() {
        let pps = [0x68, 0xce, 0x06, 0xe2];
        let record = avcc_description(&SPS, &pps).unwrap();
        assert_eq!(&record[..6], &[1, 0x42, 0xc0, 0x32, 0xff, 0xe1]);
        assert_eq!(avcc_dimensions(&record), Some((1080, 2400)));
    }

    #[test]
    fn reads_sizes_from_baseline_and_high_profile_parameter_sets() {
        // 1920x1080 High profile: 68 macroblock rows cropped by 4 rows (8 lines).
        let high = [
            0x67, 0x64, 0x00, 0x28, 0xac, 0xd9, 0x40, 0x78, 0x02, 0x27, 0xe5, 0xc0, 0x44, 0x00,
            0x00, 0x03, 0x00, 0x04, 0x00, 0x00, 0x03, 0x00, 0xc8, 0x3c, 0x60, 0xc6, 0x58,
        ];
        assert_eq!(sps_dimensions(&high), Some((1920, 1080)));
        assert_eq!(sps_dimensions(&SPS), Some((1080, 2400)));
        assert_eq!(sps_dimensions(&[0x67]), None);
    }
}
