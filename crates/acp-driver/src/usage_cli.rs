//! Bounded, non-interactive usage queries. Never put raw CLI output into errors.
use super::{AcpLaunch, DriverError, ENV_ALLOWLIST, driver_error_from_channel, lifecycle};
use agent_runtime::Pipe;
use tokio::io::AsyncReadExt;

const MAX_OUTPUT_BYTES: u64 = 256 * 1_024;
const CLI_QUERY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(18);
const CLI_EXIT_GRACE: std::time::Duration = std::time::Duration::from_millis(200);

pub(super) async fn read(
    launch: &AcpLaunch,
    name: &str,
) -> Result<(Vec<u8>, Vec<u8>), DriverError> {
    let mut command = launch.executable.command();
    command
        .args(["usage", "--json"])
        .current_dir(agent_runtime::external_path(
            launch.executable.target.temp_directory(),
        ))
        .stdio(Pipe::Null, Pipe::Piped, Pipe::Piped);
    for variable in ENV_ALLOWLIST {
        command.inherit(variable);
    }
    if name == "Muse" {
        command.env("MUSE_NO_AUTO_UPDATE", "1");
    }
    let Ok(mut child) = command.spawn() else {
        return Err(DriverError::Disconnected(format!(
            "{name} usage query could not start"
        )));
    };
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let process = lifecycle::Process::start_with_grace(child, None, CLI_EXIT_GRACE);
    let output = tokio::time::timeout(CLI_QUERY_TIMEOUT, async {
        let stdout = stdout.ok_or_else(driver_error_from_channel)?;
        let stderr = stderr.ok_or_else(driver_error_from_channel)?;
        let (stdout_bytes, stderr_bytes) = tokio::join!(read_bounded(stdout), read_bounded(stderr));
        Ok::<_, DriverError>((stdout_bytes?, stderr_bytes?))
    })
    .await
    .unwrap_or_else(|_| {
        Err(DriverError::Disconnected(format!(
            "{name} usage query timed out"
        )))
    });
    process.control.request_close();
    // Keep this helper's admission until its OS scope is proven gone.
    while process.control.closed().await.is_err() {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    output
}

async fn read_bounded(stream: agent_runtime::ProcessStream) -> Result<Vec<u8>, DriverError> {
    let mut buffer = Vec::new();
    stream
        .take(MAX_OUTPUT_BYTES)
        .read_to_end(&mut buffer)
        .await
        .map_err(|_| driver_error_from_channel())?;
    Ok(buffer)
}
