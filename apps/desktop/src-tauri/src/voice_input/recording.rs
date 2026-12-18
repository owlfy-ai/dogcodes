use anyhow::{Context, Result, ensure};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;
use tokio::sync::oneshot;

pub(super) const MAX_SECONDS: u32 = 60;

/// Microphone samples as they arrive: mono i16 at the device rate.
#[derive(Clone)]
pub(super) struct Audio {
    samples: Arc<Mutex<Vec<i16>>>,
    pub rate: u32,
}

impl Audio {
    #[cfg(test)]
    pub fn for_test(rate: u32) -> Self {
        Self {
            samples: Arc::default(),
            rate,
        }
    }

    #[cfg(test)]
    pub fn push(&self, samples: &[i16]) {
        self.samples.lock().unwrap().extend_from_slice(samples);
    }

    /// A copy of the samples captured so far, starting at `from`.
    pub fn snapshot(&self, from: usize) -> Vec<i16> {
        self.samples
            .lock()
            .map(|samples| samples.get(from..).unwrap_or_default().to_vec())
            .unwrap_or_default()
    }
}

// Keep the native stream on its own thread. On some platforms CPAL streams
// cannot be moved between threads or stored directly in Tauri shared state.
pub(super) struct Recording {
    stop: mpsc::Sender<()>,
    done: oneshot::Receiver<Result<()>>,
    pub audio: Audio,
}

impl Recording {
    pub async fn start() -> Result<Self> {
        let (started, startup) = oneshot::channel();
        let (stop, stopped) = mpsc::channel();
        let (send_done, done) = oneshot::channel();
        std::thread::Builder::new()
            .name("voice-input".into())
            .spawn(move || {
                let _ = send_done.send(capture(started, stopped));
            })?;
        if let Ok(audio) = startup.await {
            Ok(Self { stop, done, audio })
        } else {
            done.await.context("microphone thread ended")??;
            anyhow::bail!("microphone failed to start")
        }
    }

    /// Stops the microphone. The samples stay readable through `audio`.
    pub async fn finish(self) -> Result<Audio> {
        let _ = self.stop.send(());
        self.done.await.context("microphone thread ended")??;
        Ok(self.audio)
    }
}

/// Whether a finished recording holds anything worth recognizing.
pub(super) fn has_signal(samples: &[i16], rate: u32) -> bool {
    samples.len() >= (rate / 4) as usize && samples.iter().any(|sample| sample.unsigned_abs() >= 32)
}

fn capture(started: oneshot::Sender<Audio>, stopped: mpsc::Receiver<()>) -> Result<()> {
    let device = cpal::default_host()
        .default_input_device()
        .context("no default microphone")?;
    let supported = device.default_input_config()?;
    let config = supported.config();
    let max_samples = (config.sample_rate.0 * MAX_SECONDS) as usize;
    let samples = Arc::new(Mutex::new(Vec::<i16>::with_capacity(max_samples)));
    let error = Arc::new(Mutex::new(None));
    let stream_error = Arc::clone(&error);
    let on_error = move |error| {
        if let Ok(mut failure) = stream_error.lock() {
            *failure = Some(error);
        }
    };
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build_stream::<f32>(&device, &config, &samples, max_samples, on_error),
        SampleFormat::I16 => build_stream::<i16>(&device, &config, &samples, max_samples, on_error),
        SampleFormat::U16 => build_stream::<u16>(&device, &config, &samples, max_samples, on_error),
        SampleFormat::F64 => build_stream::<f64>(&device, &config, &samples, max_samples, on_error),
        SampleFormat::I8 => build_stream::<i8>(&device, &config, &samples, max_samples, on_error),
        SampleFormat::I24 => {
            build_stream::<cpal::I24>(&device, &config, &samples, max_samples, on_error)
        }
        SampleFormat::I32 => build_stream::<i32>(&device, &config, &samples, max_samples, on_error),
        SampleFormat::I64 => build_stream::<i64>(&device, &config, &samples, max_samples, on_error),
        SampleFormat::U8 => build_stream::<u8>(&device, &config, &samples, max_samples, on_error),
        SampleFormat::U32 => build_stream::<u32>(&device, &config, &samples, max_samples, on_error),
        SampleFormat::U64 => build_stream::<u64>(&device, &config, &samples, max_samples, on_error),
        format => anyhow::bail!("unsupported microphone sample format {format}"),
    }?;
    stream.play()?;
    let audio = Audio {
        samples,
        rate: config.sample_rate.0,
    };
    if started.send(audio).is_err()
        || matches!(
            stopped.recv_timeout(Duration::from_secs(u64::from(MAX_SECONDS))),
            Err(mpsc::RecvTimeoutError::Disconnected)
        )
    {
        return Ok(());
    }
    drop(stream);
    if let Some(error) = error
        .lock()
        .map_err(|_| anyhow::anyhow!("microphone error lock"))?
        .take()
    {
        return Err(error.into());
    }
    Ok(())
}

fn build_stream<T: SizedSample>(
    device: &cpal::Device,
    config: &StreamConfig,
    samples: &Arc<Mutex<Vec<i16>>>,
    max_samples: usize,
    on_error: impl FnMut(cpal::StreamError) + Send + 'static,
) -> Result<Stream>
where
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels);
    let channel_count = f32::from(config.channels);
    ensure!(channels > 0, "no microphone channels");
    let samples = Arc::clone(samples);
    let stream = device.build_input_stream(
        config,
        move |data: &[T], _| {
            if let Ok(mut samples) = samples.lock() {
                let remaining = max_samples.saturating_sub(samples.len());
                samples.extend(data.chunks_exact(channels).take(remaining).map(|frame| {
                    let sum = frame
                        .iter()
                        .map(|&sample| sample.to_sample::<f32>())
                        .sum::<f32>();
                    (sum / channel_count).to_sample::<i16>()
                }));
            }
        },
        on_error,
        None,
    )?;
    Ok(stream)
}

pub(super) fn wav(samples: &[i16], sample_rate: u32) -> Result<Vec<u8>> {
    let bytes = u32::try_from(samples.len() * 2)?;
    let mut wav = Vec::with_capacity(44 + samples.len() * 2);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(bytes + 36).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&bytes.to_le_bytes());
    for sample in samples {
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    Ok(wav)
}
