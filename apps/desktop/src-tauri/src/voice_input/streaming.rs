//! Live dictation on top of an offline recognizer.
//!
//! Qwen3-ASR has no incremental decoder, so the open stretch of speech is
//! recognized again from its start every hop. Any word in it may change as
//! more context arrives. Context is what keeps recognition accurate, so the
//! stretch is only cut, and its text locked, once it grows too long to
//! re-decode cheaply; the cut goes where the recording is quietest.
//!
//! Even a cut at a real pause costs accuracy: the model settles unclear words
//! from the whole utterance, and a few seconds of earlier audio do not bring
//! that back. The live text is therefore a preview, and the result is one
//! more pass over the whole recording once the microphone stops.
//!
//! Loudness is not used to decide whether someone is speaking: on a quiet
//! microphone in a noisy room, speech can sit barely above the noise, and an
//! energy threshold then cuts sentences in half or holds back their drafts.

use super::inference::Server;
use super::recording::{Audio, MAX_SECONDS, has_signal, wav};
use anyhow::Result;
use serde::Serialize;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::ipc::Channel;
use tokio::sync::watch;
use tokio::task::JoinHandle;

const FRAMES_PER_SECOND: usize = 50; // 20 ms frames
/// Shortest pause between two recognitions of the open stretch.
const HOP: Duration = Duration::from_millis(600);
/// Past this length the open stretch is cut, to bound the re-decoding cost.
/// Metal re-decodes a whole 50 s recording in about 1 s, so there it is never
/// cut; the CPU build takes about 1 s for 12 s, and much longer on slow PCs.
const MAX_OPEN_FRAMES: usize = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    (MAX_SECONDS as usize + 1) * FRAMES_PER_SECOND
} else {
    12 * FRAMES_PER_SECOND
};
/// The cut never leaves less than this much context behind it...
const MIN_KEPT_FRAMES: usize = MAX_OPEN_FRAMES / 2;
/// ...nor falls in the last second, which may be the middle of a word.
const TAIL_FRAMES: usize = FRAMES_PER_SECOND;
/// The cut goes in the middle of the quietest stretch this long.
const CUT_WINDOW_FRAMES: usize = FRAMES_PER_SECOND / 2;
/// Shortest open stretch worth recognizing, in frames.
const MIN_DRAFT_FRAMES: usize = 15;

#[derive(Clone, Serialize)]
pub(crate) struct Partial {
    pub text: String,
}

/// One recognition, kept to diagnose a recording in development builds.
#[derive(Serialize)]
pub(super) struct Step {
    /// `draft`, `commit` or `final`.
    kind: &'static str,
    /// Length of the recording when the step started, in seconds.
    heard: f32,
    /// The stretch of the recording recognized, in seconds.
    from: f32,
    to: f32,
    millis: u128,
    text: String,
}

/// Bookkeeping over the levels of a growing recording.
pub(super) struct Dictation {
    rate: u32,
    frame: usize,
    levels: Vec<f32>,
    /// First frame of the stretch still open.
    start: usize,
    committed: String,
    pub steps: Vec<Step>,
}

impl Dictation {
    pub fn new(rate: u32) -> Self {
        Self {
            rate,
            frame: (rate as usize / FRAMES_PER_SECOND).max(1),
            levels: Vec::new(),
            start: 0,
            committed: String::new(),
            steps: Vec::new(),
        }
    }

    pub fn levels(&self) -> &[f32] {
        &self.levels
    }

    /// Recognizes `audio`, which starts at sample `from`, and records the step.
    #[allow(clippy::cast_precision_loss)]
    async fn recognize(
        &mut self,
        kind: &'static str,
        server: &Server,
        audio: &[i16],
        from: usize,
        heard: usize,
        prompt: Option<&str>,
    ) -> Result<String> {
        let started = Instant::now();
        let text = server.transcribe(wav(audio, self.rate)?, prompt).await?;
        let seconds = |samples: usize| samples as f32 / self.rate as f32;
        self.steps.push(Step {
            kind,
            heard: seconds(heard),
            from: seconds(from),
            to: seconds(from + audio.len()),
            millis: started.elapsed().as_millis(),
            text: text.clone(),
        });
        Ok(text)
    }

    /// Sample index where the open stretch starts.
    pub fn start_sample(&self) -> usize {
        self.start * self.frame
    }

    /// Takes in `samples`, which begin at sample `offset` of the recording and
    /// must cover everything not fed yet.
    #[allow(clippy::cast_precision_loss)] // a frame holds at most a few thousand samples
    pub fn feed(&mut self, samples: &[i16], offset: usize) {
        loop {
            let begin = self.levels.len() * self.frame;
            let Some(frame) = begin
                .checked_sub(offset)
                .and_then(|at| samples.get(at..at + self.frame))
            else {
                return;
            };
            let energy = frame
                .iter()
                .map(|&sample| f32::from(sample).powi(2))
                .sum::<f32>();
            self.levels.push((energy / frame.len() as f32).sqrt());
        }
    }

    /// Where to cut the open stretch, once it has grown too long: the middle
    /// of its quietest half second, which is most likely a pause.
    pub fn boundary(&self) -> Option<usize> {
        if self.levels.len() - self.start <= MAX_OPEN_FRAMES {
            return None;
        }
        let begin = self.start + MIN_KEPT_FRAMES;
        let end = self.levels.len() - TAIL_FRAMES - CUT_WINDOW_FRAMES;
        let mut sum = self.levels[begin..begin + CUT_WINDOW_FRAMES]
            .iter()
            .sum::<f32>();
        let mut quietest = (sum, begin);
        for at in begin + 1..=end {
            sum += self.levels[at + CUT_WINDOW_FRAMES - 1] - self.levels[at - 1];
            if sum < quietest.0 {
                quietest = (sum, at);
            }
        }
        Some(quietest.1 + CUT_WINDOW_FRAMES / 2)
    }

    /// Whether the open stretch is long enough to recognize.
    pub fn has_audio(&self) -> bool {
        self.levels.len() >= self.start + MIN_DRAFT_FRAMES
    }

    /// Locks the open stretch, ending at frame `end`, with its final `text`.
    pub fn commit(&mut self, end: usize, text: &str) {
        self.committed = join(&self.committed, text);
        self.start = end;
    }

    /// The whole transcript, with `draft` as the open stretch.
    pub fn text(&self, draft: &str) -> String {
        join(&self.committed, draft)
    }

    fn sentence<'a>(&self, samples: &'a [i16], offset: usize, end: Option<usize>) -> &'a [i16] {
        let from = self
            .start_sample()
            .saturating_sub(offset)
            .min(samples.len());
        let to = end.map_or(samples.len(), |end| {
            (end * self.frame)
                .saturating_sub(offset)
                .clamp(from, samples.len())
        });
        &samples[from..to]
    }
}

/// Joins two pieces of transcript. Latin words need a space; CJK text does not.
fn join(left: &str, right: &str) -> String {
    let (left, right) = (left.trim_end(), right.trim_start());
    let space = left
        .chars()
        .last()
        .is_some_and(|c| c.is_ascii() && !c.is_ascii_whitespace())
        && right
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric());
    let mut text = String::with_capacity(left.len() + right.len() + 1);
    text.push_str(left);
    if space {
        text.push(' ');
    }
    text.push_str(right);
    text
}

/// What the live loop hands over when the recording ends.
pub(super) struct Outcome {
    pub dictation: Dictation,
    pub server: Option<Arc<Server>>,
    pub prompt: Option<String>,
}

/// The live loop of one recording. Dropping it stops the loop at once.
pub(super) struct Stream {
    stop: watch::Sender<bool>,
    task: JoinHandle<Outcome>,
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Stream {
    pub fn spawn(
        audio: Audio,
        server: impl Future<Output = Result<Arc<Server>>> + Send + 'static,
        prompt: impl Future<Output = Option<String>> + Send + 'static,
        partial: Channel<Partial>,
    ) -> Self {
        let (stop, stopped) = watch::channel(false);
        let task = tokio::spawn(async move {
            let (server, prompt) = tokio::join!(server, prompt);
            run(audio, server, prompt, partial, stopped).await
        });
        Self { stop, task }
    }

    /// Lets the hop in flight finish, then hands over the state.
    pub async fn finish(mut self) -> Option<Outcome> {
        let _ = self.stop.send(true);
        (&mut self.task).await.ok()
    }
}

async fn run(
    audio: Audio,
    server: Result<Arc<Server>>,
    prompt: Option<String>,
    partial: Channel<Partial>,
    mut stopped: watch::Receiver<bool>,
) -> Outcome {
    let mut dictation = Dictation::new(audio.rate);
    // The server is needed for the final pass too, so its startup is not cut short.
    let server = match server {
        Ok(server) => server,
        Err(error) => {
            eprintln!("voice input live recognition unavailable: {error:#}");
            return Outcome {
                dictation,
                server: None,
                prompt,
            };
        }
    };
    let mut shown = String::new();
    while !*stopped.borrow() {
        let offset = dictation.start_sample();
        let samples = audio.snapshot(offset);
        dictation.feed(&samples, offset);
        let started = Instant::now();
        // Stopping drops the hop in flight: the final pass recognizes everything
        // again, and should not wait behind a preview nobody will see.
        let result = tokio::select! {
            result = hop(&server, &mut dictation, &samples, offset, prompt.as_deref()) => result,
            _ = stopped.wait_for(|stop| *stop) => break,
        };
        let busy = started.elapsed();
        let text = match result {
            Ok(text) => text,
            Err(error) => {
                eprintln!("voice input live recognition failed: {error:#}");
                None
            }
        };
        if let Some(text) = text.filter(|text| *text != shown) {
            shown = text;
            let _ = partial.send(Partial {
                text: shown.clone(),
            });
        }
        tokio::select! {
            _ = stopped.wait_for(|stop| *stop) => {}
            () = tokio::time::sleep(pause(busy)) => {}
        }
    }
    Outcome {
        dictation,
        server: Some(server),
        prompt,
    }
}

/// Time to wait after a hop that took `busy`: at least as long as the hop
/// itself, so live recognition keeps a slow device busy at most half the time.
fn pause(busy: Duration) -> Duration {
    HOP.max(busy)
}

/// Recognizes the open stretch once, cutting it first if it grew too long.
/// Returns the transcript to show, or `None` when there is nothing new.
async fn hop(
    server: &Server,
    dictation: &mut Dictation,
    samples: &[i16],
    offset: usize,
    prompt: Option<&str>,
) -> Result<Option<String>> {
    let heard = offset + samples.len();
    let mut committed = false;
    if let Some(end) = dictation.boundary() {
        let audio = dictation.sentence(samples, offset, Some(end));
        let text = if has_signal(audio, dictation.rate) {
            let from = dictation.start_sample();
            dictation
                .recognize("commit", server, audio, from, heard, prompt)
                .await?
        } else {
            String::new()
        };
        dictation.commit(end, &text);
        committed = true;
    }
    // After a cut, the rest is recognized right away: showing the locked text
    // alone would make everything after the cut vanish until the next hop.
    let audio = dictation.sentence(samples, offset, None);
    if !dictation.has_audio() || !has_signal(audio, dictation.rate) {
        return Ok(committed.then(|| dictation.text("")));
    }
    let from = dictation.start_sample();
    let draft = dictation
        .recognize("draft", server, audio, from, heard, prompt)
        .await?;
    Ok(Some(dictation.text(&draft)))
}

/// Recognizes the whole recording once the microphone has stopped, so no
/// word is left settled without the context of the rest.
pub(super) async fn finish(
    server: &Server,
    dictation: &mut Dictation,
    audio: &Audio,
    prompt: Option<&str>,
) -> Result<String> {
    let samples = audio.snapshot(0);
    if !has_signal(&samples, audio.rate) {
        return Ok(String::new());
    }
    let text = dictation
        .recognize("final", server, &samples, 0, samples.len(), prompt)
        .await?;
    Ok(text.trim().to_owned())
}

#[cfg(test)]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]
mod tests {
    use super::*;

    const RATE: u32 = 16_000;
    const FRAME: usize = RATE as usize / FRAMES_PER_SECOND;

    /// `pattern` is a list of (seconds, loud) stretches.
    fn signal(pattern: &[(f32, bool)]) -> Vec<i16> {
        pattern
            .iter()
            .flat_map(|&(seconds, loud)| {
                let count = (seconds * RATE as f32) as usize;
                (0..count).map(move |i| {
                    let amplitude = if loud { 3000.0 } else { 20.0 };
                    (amplitude * (i as f32 * 0.3).sin()) as i16
                })
            })
            .collect()
    }

    fn fed(samples: &[i16]) -> Dictation {
        let mut dictation = Dictation::new(RATE);
        dictation.feed(samples, 0);
        dictation
    }

    #[test]
    fn pauses_do_not_cut_a_stretch_that_is_still_short() {
        let max = MAX_OPEN_FRAMES as f32 / FRAMES_PER_SECOND as f32;
        let dictation = fed(&signal(&[(1.0, true), (2.0, false), (max - 4.0, true)]));
        assert!(dictation.boundary().is_none());
        assert!(dictation.has_audio());
        assert!(!fed(&signal(&[(0.2, true)])).has_audio());
    }

    #[test]
    fn a_long_stretch_is_cut_at_its_quietest_point_keeping_context() {
        let max = MAX_OPEN_FRAMES as f32 / FRAMES_PER_SECOND as f32;
        // A dip early on is too close to the start to leave enough context;
        // the later, shorter dip is used instead.
        let at = max * 0.75;
        let dictation = fed(&signal(&[
            (1.0, true),
            (1.0, false),
            (at - 2.0, true),
            (0.4, false),
            (max - at, true),
        ]));
        let end = dictation.boundary().unwrap();
        let dip = (at * FRAMES_PER_SECOND as f32) as usize;
        assert!((dip..dip + 20).contains(&end), "{end} vs {dip}");
    }

    #[test]
    fn committed_stretches_move_the_window_and_accumulate_text() {
        let samples = signal(&[(3.0, true)]);
        let mut dictation = fed(&samples);
        dictation.commit(50, "Hello there.");
        assert_eq!(dictation.start_sample(), 50 * FRAME);
        assert_eq!(
            dictation.sentence(&samples, 0, None).len(),
            samples.len() - 50 * FRAME
        );
        assert_eq!(dictation.text("General"), "Hello there. General");
    }

    #[test]
    fn feeding_from_an_offset_only_adds_new_frames() {
        let samples = signal(&[(1.0, true), (1.0, false)]);
        let mut dictation = Dictation::new(RATE);
        dictation.feed(&samples[..RATE as usize / 2 + 7], 0);
        assert_eq!(dictation.levels.len(), 25);
        let offset = 10 * FRAME;
        dictation.feed(&samples[offset..], offset);
        assert_eq!(dictation.levels.len(), 100);
    }

    #[test]
    fn slow_recognition_lengthens_the_pause_between_hops() {
        assert_eq!(pause(Duration::from_millis(100)), HOP);
        assert_eq!(pause(Duration::from_secs(2)), Duration::from_secs(2));
    }

    #[test]
    fn apple_silicon_never_cuts_a_recording_within_its_limit() {
        if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            let dictation = fed(&signal(&[(MAX_SECONDS as f32, true)]));
            assert!(dictation.boundary().is_none());
        }
    }

    #[test]
    fn transcripts_join_with_spaces_only_between_latin_words() {
        assert_eq!(join("你好。", "今天"), "你好。今天");
        assert_eq!(join("Hello.", "world"), "Hello. world");
        assert_eq!(join("用 Claude", "Code 跑"), "用 Claude Code 跑");
        assert_eq!(join("", "hi"), "hi");
        assert_eq!(join("hi", ""), "hi");
        assert_eq!(join("Hello.", "你好"), "Hello.你好");
    }

    /// Plays `DOGCODES_TEST_ASR_WAV` (16-bit mono PCM) into the live loop in
    /// real time and prints every partial transcript. `DOGCODES_TEST_ASR_PROMPT`
    /// optionally names a file holding the hotword prompt.
    #[tokio::test]
    #[ignore = "requires local ASR assets and a voice fixture"]
    async fn live_dictation_fixture() {
        use super::super::assets::Assets;
        use std::sync::Mutex;
        let assets =
            Assets::for_platform(std::env::var_os("DOGCODES_TEST_ASR_DIR").unwrap().into())
                .unwrap();
        let wav = std::fs::read(std::env::var_os("DOGCODES_TEST_ASR_WAV").unwrap()).unwrap();
        let data = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
        let rate = u32::from_le_bytes(wav[24..28].try_into().unwrap());
        let samples: Vec<i16> = wav[data..]
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect();
        let prompt = std::env::var_os("DOGCODES_TEST_ASR_PROMPT")
            .map(|path| std::fs::read_to_string(path).unwrap());
        let audio = Audio::for_test(rate);
        let server = Arc::new(Server::start(&assets).await.unwrap());
        let started = std::time::Instant::now();
        let partials = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&partials);
        let channel = Channel::new(move |body| {
            if let tauri::ipc::InvokeResponseBody::Json(json) = body {
                let text = serde_json::from_str::<serde_json::Value>(&json).unwrap()["text"]
                    .as_str()
                    .unwrap()
                    .to_owned();
                println!("{:5.1}s {text}", started.elapsed().as_secs_f32());
                seen.lock().unwrap().push(text);
            }
            Ok(())
        });
        let live = Arc::clone(&server);
        let stream = Stream::spawn(
            audio.clone(),
            async move { Ok(live) },
            std::future::ready(prompt.clone()),
            channel,
        );
        for chunk in samples.chunks(rate as usize / 10) {
            audio.push(chunk);
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let stopping = std::time::Instant::now();
        let mut outcome = stream.finish().await.unwrap();
        let text = finish(&server, &mut outcome.dictation, &audio, prompt.as_deref())
            .await
            .unwrap();
        println!(
            "final after {:.2}s: {text}\ncommitted: {}",
            stopping.elapsed().as_secs_f32(),
            outcome.dictation.committed
        );
        for step in outcome.dictation.steps.iter().filter(|s| s.kind != "draft") {
            println!(
                "{} {:.2}s..{:.2}s {}",
                step.kind, step.from, step.to, step.text
            );
        }
        assert!(!partials.lock().unwrap().is_empty());
        assert!(!text.is_empty());
    }
}
