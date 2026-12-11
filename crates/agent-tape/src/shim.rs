//! The two process roles of the shim binary.

use std::{
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
};

use crate::{
    MISMATCH_EXIT,
    replay::{Output, Replayer},
    tape::{self, Event, Line, Substitutions, TAPE_VERSION},
};

/// Runs the real CLI and records both directions. Each line is recorded
/// before it is forwarded, so anything caused by a line is recorded after it.
pub(crate) fn record(
    real: &Path,
    directory: &Path,
    subs: &Substitutions,
    env: &[(String, String)],
    args: &[String],
) -> i32 {
    let tape = match create_tape(directory) {
        Ok(tape) => Arc::new(Mutex::new(tape)),
        Err(error) => {
            eprintln!(
                "agent-tape: cannot create a tape in {}: {error}",
                directory.display()
            );
            return 2;
        }
    };
    let hidden_args = args.iter().map(|arg| subs.hide(arg)).collect();
    write_event(
        &tape,
        &Event::Start {
            version: TAPE_VERSION,
            args: hidden_args,
        },
    );
    let mut child = match Command::new(real)
        .args(args)
        .envs(env.iter().map(|(key, value)| (key, value)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            eprintln!("agent-tape: cannot start {}: {error}", real.display());
            return 127;
        }
    };
    let mut child_stdin = child.stdin.take().expect("piped stdin");
    let child_stdout = child.stdout.take().expect("piped stdout");
    let child_stderr = child.stderr.take().expect("piped stderr");

    let input_tape = Arc::clone(&tape);
    let input_subs = subs.clone();
    // Not joined: our stdin can stay open after the agent exits.
    std::thread::spawn(move || {
        let mut reader = BufReader::new(std::io::stdin().lock());
        while let Some(raw) = read_line(&mut reader) {
            write_event(&input_tape, &Event::In(normalize(&raw.text, &input_subs)));
            if child_stdin
                .write_all(&raw.bytes)
                .and_then(|()| child_stdin.flush())
                .is_err()
            {
                break;
            }
        }
    });
    let output_tape = Arc::clone(&tape);
    let output_subs = subs.clone();
    let stdout = std::thread::spawn(move || {
        let mut reader = BufReader::new(child_stdout);
        let mut stdout = std::io::stdout();
        while let Some(raw) = read_line(&mut reader) {
            write_event(
                &output_tape,
                &Event::Out(normalize(&raw.text, &output_subs)),
            );
            if stdout
                .write_all(&raw.bytes)
                .and_then(|()| stdout.flush())
                .is_err()
            {
                break;
            }
        }
    });
    let error_tape = Arc::clone(&tape);
    let error_subs = subs.clone();
    let stderr = std::thread::spawn(move || {
        let mut reader = BufReader::new(child_stderr);
        let mut stderr = std::io::stderr();
        while let Some(raw) = read_line(&mut reader) {
            write_event(
                &error_tape,
                &Event::Err {
                    text: error_subs.hide(&raw.text),
                },
            );
            let _ = stderr.write_all(&raw.bytes).and_then(|()| stderr.flush());
        }
    });
    let status = child.wait();
    let _ = stdout.join();
    let _ = stderr.join();
    let code = status.ok().and_then(|status| status.code());
    write_event(&tape, &Event::Exit { code });
    code.unwrap_or(1)
}

/// Plays the earliest unclaimed recording started with the same arguments.
pub(crate) fn replay(directory: &Path, state: &Path, subs: &Substitutions, args: &[String]) -> i32 {
    let hidden_args: Vec<String> = args.iter().map(|arg| subs.hide(arg)).collect();
    let _ = std::fs::create_dir_all(state);
    let Some((name, events, generated)) = claim(directory, state, &hidden_args) else {
        report(
            state,
            "(no recording)",
            &format!("process args {hidden_args:?}"),
            &[],
        );
        return MISMATCH_EXIT;
    };
    // Ids the driver generated for this run replace the recorded ones everywhere.
    let mut subs = subs.clone();
    subs.0.extend(generated);
    let subs = &subs;
    let events = events
        .into_iter()
        .map(|event| match event {
            Event::In(mut line) => {
                subs.map_line(&mut line, Substitutions::reveal);
                Event::In(line)
            }
            Event::Out(mut line) => {
                subs.map_line(&mut line, Substitutions::reveal);
                Event::Out(line)
            }
            Event::Err { text } => Event::Err {
                text: subs.reveal(&text),
            },
            other => other,
        })
        .collect();
    let mut replayer = Replayer::new(events);
    let mut reader = BufReader::new(std::io::stdin().lock());
    let mut stdout = std::io::stdout().lock();
    loop {
        for output in replayer.ready() {
            match output {
                Output::Stdout(line) => {
                    if writeln!(stdout, "{line}")
                        .and_then(|()| stdout.flush())
                        .is_err()
                    {
                        return 0;
                    }
                }
                Output::Stderr(text) => eprintln!("{text}"),
                // The recorded agent was stopped from outside; wait for that.
                Output::Exit(None) => {
                    while read_line(&mut reader).is_some() {}
                    return 0;
                }
                Output::Exit(Some(code)) => return code,
            }
        }
        let Some(raw) = read_line(&mut reader) else {
            return replayer.exit_on_eof();
        };
        if let Err(mismatch) = replayer.accept(&raw.text) {
            report(state, &name, &mismatch.received, &mismatch.expected);
            return MISMATCH_EXIT;
        }
    }
}

fn create_tape(directory: &Path) -> std::io::Result<File> {
    std::fs::create_dir_all(directory)?;
    for index in 1..10_000 {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(directory.join(format!("{index:04}.jsonl")))
        {
            Ok(file) => return Ok(file),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(std::io::Error::other("too many recordings"))
}

type Claimed = (String, Vec<Event>, Vec<(String, String)>);

fn claim(directory: &Path, state: &Path, args: &[String]) -> Option<Claimed> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(directory)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "jsonl"))
        .collect();
    files.sort();
    for path in files {
        let Ok(events) = tape::read(&path) else {
            continue;
        };
        let Some(Event::Start { args: recorded, .. }) = events.first() else {
            continue;
        };
        let Some(generated) = match_args(recorded, args) else {
            continue;
        };
        let name = path.file_name()?.to_string_lossy().into_owned();
        // A concurrent replay of the same command takes the next recording.
        if OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(state.join(format!("claim-{name}")))
            .is_ok()
        {
            return Some((name, events, generated));
        }
    }
    None
}

/// Equal arguments, except UUIDs the driver generates per run (such as a new
/// session id). Returns recorded → actual pairs for those.
fn match_args(recorded: &[String], actual: &[String]) -> Option<Vec<(String, String)>> {
    if recorded.len() != actual.len() {
        return None;
    }
    let mut generated = Vec::new();
    for (recorded, actual) in recorded.iter().zip(actual) {
        if recorded == actual {
            continue;
        }
        if !is_uuid(recorded) || !is_uuid(actual) {
            return None;
        }
        generated.push((recorded.clone(), actual.clone()));
    }
    Some(generated)
}

fn is_uuid(value: &str) -> bool {
    let groups: Vec<&str> = value.split('-').collect();
    groups.iter().map(|group| group.len()).eq([8, 4, 4, 4, 12])
        && groups
            .iter()
            .all(|group| group.chars().all(|c| c.is_ascii_hexdigit()))
}

fn report(state: &Path, tape: &str, received: &str, expected: &[String]) {
    eprintln!("agent-tape: {tape} cannot answer {received}; waiting for {expected:?}");
    let report = serde_json::json!({"tape": tape, "received": received, "expected": expected});
    let _ = std::fs::write(
        state.join(format!("mismatch-{}.json", std::process::id())),
        serde_json::to_vec_pretty(&report).unwrap_or_default(),
    );
}

fn normalize(raw: &str, subs: &Substitutions) -> Line {
    let mut line = Line::parse(raw);
    subs.map_line(&mut line, Substitutions::hide);
    if let Some(frame) = line.frame.as_mut() {
        tape::redact(frame);
    }
    line
}

fn write_event(tape: &Mutex<File>, event: &Event) {
    let Ok(mut line) = serde_json::to_vec(event) else {
        return;
    };
    line.push(b'\n');
    if let Ok(mut file) = tape.lock() {
        let _ = file.write_all(&line).and_then(|()| file.flush());
    }
}

struct RawLine {
    /// Exactly what was read, newline included.
    bytes: Vec<u8>,
    text: String,
}

fn read_line(reader: &mut impl BufRead) -> Option<RawLine> {
    let mut bytes = Vec::new();
    match reader.read_until(b'\n', &mut bytes) {
        Ok(0) | Err(_) => None,
        Ok(_) => {
            let text = String::from_utf8_lossy(&bytes)
                .trim_end_matches(['\n', '\r'])
                .to_owned();
            Some(RawLine { bytes, text })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_session_ids_match_but_other_arguments_must_be_equal() {
        let recorded =
            ["-p", "--session-id", "8843d662-4af6-46e6-8a54-d0975215c9be"].map(String::from);
        let actual =
            ["-p", "--session-id", "0b5f0c1e-1111-4222-8333-444455556666"].map(String::from);
        assert_eq!(
            match_args(&recorded, &actual),
            Some(vec![(recorded[2].clone(), actual[2].clone())])
        );
        let resumed = ["-p", "--resume", "0b5f0c1e-1111-4222-8333-444455556666"].map(String::from);
        assert_eq!(match_args(&recorded, &resumed), None);
    }
}
