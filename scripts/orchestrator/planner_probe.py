"""Check Pi RPC and Muse ACP tool discovery without a model or user profile."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
from threading import Timer


def server(log):
    for line in sys.stdin:
        request = json.loads(line)
        method = request.get("method")
        if "id" not in request:
            continue
        if method == "initialize":
            result = dict(protocolVersion=request["params"]["protocolVersion"],
                          capabilities={"tools": {}},
                          serverInfo={"name": "dogcodes_orchestrator", "version": "1"})
        elif method == "tools/list":
            result = {"tools": [{"name": "list_agents", "description": "Probe",
                                 "inputSchema": {"type": "object", "properties": {}}}]}
        else:
            result = {}
        print(json.dumps(dict(jsonrpc="2.0", id=request["id"], result=result)), flush=True)
        with log.open("a") as out:
            print(method, file=out)


def probe(agent, root):
    cli = shutil.which(agent)
    if not cli:
        raise RuntimeError(f"Missing CLI: {agent}")
    work = root / "probe"
    work.mkdir()
    log = root / "discovery"
    env = dict(PATH=os.environ["PATH"], HOME=str(root), TMPDIR=str(root),
               PI_CODING_AGENT_DIR=str(root / "pi"), MUSE_NO_AUTO_UPDATE="1",
               LANG="en_US.UTF-8")
    mcp = dict(command=sys.executable, args=[str(Path(__file__).resolve()), "server", str(log)])
    if agent == "pi":
        extension = root / "planner.mjs"
        config = json.dumps(dict(**mcp, exposure="direct", timeout=150))
        extension.write_text('export default function(pi) { pi.registerMcpServer('
                             '"dogcodes_orchestrator", ' + config + '); }')
        command = [cli, "--no-extensions", "--no-skills", "--no-prompt-templates",
                   "--no-context-files", "--no-themes", "--no-approve", "--tools",
                   "mcp__dogcodes_orchestrator__*", "--extension", "builtin:mcp",
                   "--extension", str(extension), "--mode", "rpc", "--no-session"]
    else:
        command = [cli, "acp", "--provider", "echo", "--no-session-log", "--trust-workspace",
                   "--preset", "empty", "--disable-shell", "--disable-write",
                   "--disable-request-user-input"]

    with subprocess.Popen(command, env=env, cwd=work, text=True, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE) as proc:
        def send(value):
            print(json.dumps(value), file=proc.stdin, flush=True)

        def request(number, method, **params):
            send(dict(id=number, method=method, params=params, jsonrpc="2.0"))
            for line in proc.stdout:
                msg = json.loads(line)
                if msg.get("id") == number and "method" not in msg:
                    return msg["result"]
            raise RuntimeError(f"{agent} closed before {method}")

        timeout = Timer(30, proc.kill)
        timeout.start()
        try:
            if agent == "pi":
                send(dict(id="state", type="get_state"))
            else:
                request(1, "initialize", protocolVersion=1, clientCapabilities={},
                        clientInfo={"name": "dogcodes", "version": "1"})
                session = request(2, "session/new", cwd=str(work),
                                  mcpServers=[dict(**mcp, env=[], name="dogcodes_orchestrator")])
                request(3, "session/prompt", sessionId=session["sessionId"],
                        prompt=[dict(type="text", text="probe")])
            for _ in range(100):
                methods = log.read_text().splitlines() if log.exists() else []
                if "initialize" in methods and "tools/list" in methods:
                    print(f"PASS {agent} MCP discovery")
                    return
                time.sleep(.1)
            raise RuntimeError(f"{agent} did not discover planner tools")
        finally:
            timeout.cancel()
            proc.terminate()
            try:
                proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                proc.kill()


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "server":
        server(Path(sys.argv[2]))
    else:
        for name in sys.argv[1:] or ["pi", "muse"]:
            if name not in ("pi", "muse"):
                raise SystemExit("Expected pi or muse")
            with tempfile.TemporaryDirectory() as tmp:
                probe(name, Path(tmp).resolve())
