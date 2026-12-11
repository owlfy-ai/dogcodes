# agent-tape

Records real agent CLI traffic once, then replays it to the driver in every test run, without the CLI, an account or quota.

## How it works

`agent-tape` is a binary that stands in for the agent executable. Drivers start agents with a cleared environment, so it reads its configuration from a sidecar file next to itself (`<executable>.tape.json`, written by `agent_tape::install`).

- **Record**: starts the real CLI, forwards stdin/stdout/stderr and writes every line to `NNNN.jsonl`, one file per process. Each line is written before it is forwarded, so whatever it causes comes after it in the tape. Workspace, temp and home paths become `{{WORKSPACE}}`, `{{TMP}}` and `{{HOME}}`, and credential-like fields (`token`, `email`, `authorization`, …) become `[REDACTED]`.
- **Replay**: picks the earliest unclaimed recording started with the same arguments and plays it as a partial order: a recorded output is sent once every input recorded before it has arrived. Inputs are matched by protocol shape (method, `type`/subtype, or the id they answer), never by payload, and may arrive in any order. Responses are rewritten to the request ids the driver actually sent. Input the tape cannot answer ends the process with exit code 86 and a `mismatch-<pid>.json` report.

## Real agent scenarios

`tests/real_agents.rs` runs `basic_turn`, `approval_decline` and `interrupt` through the same driver construction the desktop app uses. Each `tapes/<agent>/<scenario>/` is replayed, and the driver events must equal the `events.json` saved when it was recorded.

Recordings never use your own agent config: a real CLI sends its whole context (your command rules, AGENTS.md, hooks, plugins, MCP servers, account details) over the wire. The CLI runs against an isolated config directory instead (`CODEX_HOME`, `CLAUDE_CONFIG_DIR`) under `~/.cache/dogcodes-agent-tape/<agent>`, or under `$AGENT_TAPE_HOME/<agent>` if you set that. Codex also gets `HOME` inside that directory, because it reads `~/.agents/skills` whatever `CODEX_HOME` says, and a harness-owned `config.toml` that turns off account connectors (`features.apps`). Sign in there once. This is a separate login and does not touch your normal one:

```sh
mkdir -p ~/.cache/dogcodes-agent-tape/codex
CODEX_HOME=~/.cache/dogcodes-agent-tape/codex codex login
mkdir -p ~/.cache/dogcodes-agent-tape/claude-code
CLAUDE_CONFIG_DIR=~/.cache/dogcodes-agent-tape/claude-code claude auth login
```

Then record (this uses that account's quota):

```sh
AGENT_TAPE_RECORD=claude-code AGENT_TAPE_REAL="$(which claude)" \
  cargo test -p agent-tape --test real_agents -- --nocapture
```

`AGENT_TAPE_SCENARIOS=basic_turn,interrupt` limits the run. Agents without an isolated config directory wired in the harness cannot be recorded yet.

A recording is deleted, and the run fails, when it contains something that looks like an API key, a JWT, an email address, this machine's home path or its host name. The host name is recorded as `{{HOST}}`, and account identity fields (`organization`, `userId`, …) become `[REDACTED]`. `committed_tapes_look_free_of_secrets` repeats that check on every test run. Still read a tape before committing it: prompts and tool output can contain private data no pattern catches.

When a driver change alters events on purpose, re-record that agent. When a tape fails on unexpected traffic, the driver now behaves differently from the recorded CLI. Check the change against the real CLI before re-recording.

## Limits

- Timing is not replayed. Behavior that depends on how long the agent takes (timeouts, races) needs other tests.
- Concurrent processes started with identical arguments are matched in creation order.
- ZCode and Antigravity are not wired into the scenarios yet. Windows needs a copy of the shim with `.exe`, which `install` handles, but the round-trip tests run on Unix only.
