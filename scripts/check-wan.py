"""Exercise two isolated desktop identities. Does not imply two physical networks."""
import argparse
import json
import os
from pathlib import Path
import secrets
import socket
import subprocess
import tempfile
import time
import urllib.request

ROOT = Path(__file__).resolve().parents[1]


def desktop_tests():
    output = subprocess.check_output(
        ["cargo", "test", "--locked", "-p", "desktop", "--lib", "--no-run", "--message-format=json"],
        cwd=ROOT, text=True,
    )
    return next(row["executable"] for row in map(json.loads, output.splitlines())
                if row.get("executable") and row.get("target", {}).get("name") == "desktop_lib")


def exercise(executable, env):
    for relay in (True, False):
        settings = env.copy()
        if relay:
            settings["DOGCODES_WAN_TEST_RELAY"] = "1"
        else:
            settings.pop("DOGCODES_WAN_TEST_RELAY", None)
        subprocess.run([executable, "--ignored", "--nocapture", "--exact",
                        "daemon::lan::tests::wan_relay_roundtrip"], env=settings,
                       check=True, timeout=240)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--public", action="store_true", help="Register temporary devices on the existing public service")
    parser.add_argument("--server", type=Path, default=ROOT.parent / "dogcodes-server/target/debug/dogcodes-server")
    args = parser.parse_args()
    binary = desktop_tests()
    env = os.environ.copy()
    env.pop("DOGCODES_WAN_TEST_PORT", None)
    env.pop("DOGCODES_WAN_PUBLIC_TEST", None)
    if args.public:
        exercise(binary, dict(env, DOGCODES_WAN_PUBLIC_TEST="1"))
        return
    with tempfile.TemporaryDirectory(prefix="dogcodes-wan-") as directory:
        with socket.socket() as public, socket.socket() as admin:
            public.bind(("127.0.0.1", 0))
            admin.bind(("127.0.0.1", 0))
            port = str(public.getsockname()[1])
            admin_port = str(admin.getsockname()[1])
        server_env = dict(env, DOGCODES_LISTEN="127.0.0.1:" + port,
                          DOGCODES_ADMIN_LISTEN="127.0.0.1:" + admin_port,
                          DOGCODES_ADMIN_TOKEN=secrets.token_hex(32),
                          DOGCODES_DATA_FILE=str(Path(directory) / "test.sqlite"))
        server = subprocess.Popen([str(args.server.resolve())], env=server_env)
        try:
            for _ in range(50):
                if server.poll() is not None:
                    raise RuntimeError("Relay exited during startup")
                try:
                    with urllib.request.urlopen("http://127.0.0.1:" + port + "/healthz", timeout=1) as response:
                        if response.status == 200:
                            break
                except OSError:
                    time.sleep(0.1)
            else:
                raise TimeoutError("Relay is not healthy")
            exercise(binary, dict(env, DOGCODES_WAN_TEST_PORT=port))
        finally:
            server.terminate()
            server.wait(timeout=10)


if __name__ == "__main__":
    main()
