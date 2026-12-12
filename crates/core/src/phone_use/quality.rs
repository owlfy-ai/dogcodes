//! Choose encoder settings on the execution host, before video crosses SSH.
use super::driver::Driver;
use agent_runtime::Pipe;
use std::time::{Duration, Instant};
use tokio::{io::AsyncReadExt, sync::Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Quality {
    Low,
    Medium,
    High,
    Local,
}

impl Quality {
    /// Bitrate, frame rate, maximum long edge.
    pub(super) fn settings(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Low => ("600000", "20", "800"),
            Self::Medium => ("1600000", "30", "1280"),
            Self::High => ("4000000", "60", "1600"),
            Self::Local => ("8000000", "60", "1920"),
        }
    }

    fn measured(elapsed: Duration) -> Self {
        // Budget roughly half the observed rate for video, leaving room for
        // key frames, input and the rest of the execution target connection.
        match elapsed.as_millis() {
            0..=95 => Self::High,
            96..=240 => Self::Medium,
            _ => Self::Low,
        }
    }
}

struct Sample {
    time: Instant,
    quality: Quality,
    candidate: Quality,
    streak: u8,
}

impl Sample {
    fn update(&mut self, measured: Quality) {
        if measured != self.candidate {
            self.candidate = measured;
            self.streak = 0;
        }
        self.streak = self.streak.saturating_add(1);
        // Upgrades restart an encoder. Require more evidence than for congestion.
        if self.streak >= if measured > self.quality { 3 } else { 2 } {
            self.quality = measured;
        }
        self.time = Instant::now();
    }
}

#[derive(Default)]
pub(super) struct Link(Mutex<Option<Sample>>);

impl Link {
    pub(super) async fn current(&self, driver: &Driver) -> Quality {
        if driver.target.is_local() {
            return Quality::Local;
        }
        let mut last = self.0.lock().await;
        if let Some(sample) = last.as_ref()
            && sample.time.elapsed() < Duration::from_secs(10)
        {
            return sample.quality;
        }
        let measured = tokio::time::timeout(Duration::from_millis(1200), probe(driver))
            .await
            .unwrap_or(Some(Quality::Low));
        if let Some(sample) = last.as_mut() {
            if let Some(quality) = measured {
                sample.update(quality);
            } else {
                sample.time = Instant::now();
            }
            return sample.quality;
        }
        let quality = measured.unwrap_or(Quality::Medium);
        *last = Some(Sample {
            time: Instant::now(),
            quality,
            candidate: quality,
            streak: 0,
        });
        quality
    }
}

// Measure a bounded, incompressible sample on the existing host connection.
// Exclude the time to launch the remote process and retire it on cancellation.
async fn probe(driver: &Driver) -> Option<Quality> {
    let mut command = driver.command("head");
    command
        .args(["-c", "98304", "/dev/urandom"])
        .stdio(Pipe::Null, Pipe::Piped, Pipe::Null);
    let mut child = command.spawn().ok()?;
    let mut stream = child.stdout.take()?;
    stream.read_u8().await.ok()?;
    let start = Instant::now();
    let mut bytes = vec![0; 98303];
    stream.read_exact(&mut bytes).await.ok()?;
    Some(Quality::measured(start.elapsed()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sustained_congestion_lowers_quality_and_recovery_is_slower() {
        let mut sample = Sample {
            time: Instant::now(),
            quality: Quality::High,
            candidate: Quality::High,
            streak: 0,
        };
        let slow = Quality::measured(Duration::from_millis(500));
        let fast = Quality::measured(Duration::from_millis(40));
        sample.update(slow);
        assert_eq!(sample.quality, Quality::High);
        sample.update(slow);
        assert_eq!(sample.quality, Quality::Low);
        sample.update(fast);
        sample.update(fast);
        assert_eq!(sample.quality, Quality::Low);
        sample.update(fast);
        assert_eq!(sample.quality, Quality::High);
    }
}
