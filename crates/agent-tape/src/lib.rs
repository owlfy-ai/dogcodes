//! Process-level record and replay of agent CLIs for driver tests.
//!
//! The `agent-tape` binary stands in for an agent executable. Drivers start
//! agents with a cleared environment, so the shim finds its configuration in
//! a sidecar file next to the path it was started as (`<path>.tape.json`).
//!
//! - **Record**: runs the real CLI, forwards stdio both ways and writes every
//!   line to one tape file per process, with machine paths replaced by
//!   placeholders and credential fields redacted.
//! - **Replay**: answers the driver from the tape without the real CLI.
//!
//! See `crates/agent-tape/README.md` for recording real agents.

pub mod replay;
mod shim;
pub mod tape;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use tape::Substitutions;

/// Exit status when replay meets input the tape cannot answer.
pub const MISMATCH_EXIT: i32 = 86;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Config {
    Record {
        real: PathBuf,
        tape: PathBuf,
        substitutions: Substitutions,
        /// Set for the real CLI only, e.g. an isolated config directory so
        /// the recording carries none of the user's own rules, hooks or MCP.
        #[serde(default)]
        env: Vec<(String, String)>,
    },
    Replay {
        tape: PathBuf,
        state: PathBuf,
        substitutions: Substitutions,
    },
}

/// Copies the shim to `directory/name` and writes its sidecar. A copy, not a
/// link: some drivers canonicalize the executable path before starting it.
pub fn install(
    shim: &Path,
    directory: &Path,
    name: &str,
    config: &Config,
) -> std::io::Result<PathBuf> {
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    let executable = directory.join(file);
    std::fs::copy(shim, &executable)?;
    let config = serde_json::to_vec_pretty(config).map_err(std::io::Error::other)?;
    std::fs::write(sidecar(&executable), config)?;
    Ok(executable)
}

#[must_use]
pub fn sidecar(executable: &Path) -> PathBuf {
    let mut path = executable.as_os_str().to_owned();
    path.push(".tape.json");
    PathBuf::from(path)
}

/// Mismatch reports a replay left in its state directory.
#[must_use]
pub fn mismatches(state: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(state) else {
        return Vec::new();
    };
    let mut reports: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("mismatch-"))
        .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
        .collect();
    reports.sort();
    reports
}

/// Entry point of the shim binary.
#[must_use]
pub fn run() -> i32 {
    let mut args = std::env::args_os();
    let invoked = args.next().map(PathBuf::from);
    let rest: Vec<String> = args.map(|arg| arg.to_string_lossy().into_owned()).collect();
    let candidates = invoked
        .into_iter()
        .chain(std::env::current_exe().ok())
        .map(|path| sidecar(&path));
    let Some(config) = candidates
        .filter_map(|path| std::fs::read(path).ok())
        .find_map(|bytes| serde_json::from_slice::<Config>(&bytes).ok())
    else {
        eprintln!("agent-tape: no <executable>.tape.json sidecar next to this shim");
        return 2;
    };
    match config {
        Config::Record {
            real,
            tape,
            substitutions,
            env,
        } => shim::record(&real, &tape, &substitutions, &env, &rest),
        Config::Replay {
            tape,
            state,
            substitutions,
        } => shim::replay(&tape, &state, &substitutions, &rest),
    }
}
