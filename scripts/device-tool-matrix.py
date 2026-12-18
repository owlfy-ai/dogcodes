"""Opt-in live model checks. Run from the repository root after building live_device_tools."""
import argparse
import concurrent.futures
import json
import os
from pathlib import Path
import subprocess
import sys


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--live", action="store_true", required=True, help="spends model quota")
    parser.add_argument("--binary", type=Path, default=Path("target/debug/examples/live_device_tools" + (".exe" if os.name == "nt" else "")))
    parser.add_argument("--driver", type=Path, required=True)
    parser.add_argument("--skip", action="append", default=[])
    parser.add_argument("--workflow", action="store_true", help="run a confirmed single-node workflow per agent")
    parser.add_argument("--jobs", type=int, default=2)
    parser.add_argument("providers", nargs="*")
    args = parser.parse_args()
    if args.jobs < 1:
        parser.error("--jobs must be positive")
    driver = args.driver.resolve(strict=True)
    binary = args.binary.resolve(strict=True)
    entries = json.loads(subprocess.check_output([binary, "--discover"], timeout=240))
    known = {entry["provider"] for entry in entries}
    if set(args.providers + args.skip) - known:
        parser.error("unknown provider")
    selected = [row for row in entries if not args.providers or row["provider"] in args.providers]

    if not selected:
        parser.error("no agents discovered")

    def check(row):
        name = row["provider"]
        if name in args.skip:
            return dict(provider=name, status="skipped")
        installation = next((i for i in row["installations"] if i["status"] in ("installed", "ready")), None)
        if not installation:
            return dict(provider=name, status="unavailable")
        command = [binary, name, installation["executable"], driver]
        model = os.environ.get("DOGCODES_TEST_MODEL_" + name.upper().replace("-", "_"))
        if model:
            command.append(model)
        env = os.environ.copy()
        env.pop("DOGCODES_PROBE_WORKFLOW", None)
        env.pop("DOGCODES_DEVICE_PROBE_CHILD", None)
        if args.workflow:
            env["DOGCODES_PROBE_WORKFLOW"] = "1"
        try:
            result = subprocess.run(command, env=env, capture_output=True, text=True, timeout=300)
        except subprocess.TimeoutExpired:
            return dict(provider=name, status="timeout")
        report = dict(provider=name, reason="no_probe_report")
        for line in result.stdout.splitlines():
            if line.startswith("{"):
                try:
                    value = json.loads(line)
                except json.JSONDecodeError:
                    continue
                if value.get("provider") == name and value.get("workflow") is args.workflow:
                    report = value
        success = result.returncode == 0 and report.get("completed") is True and all(
            report.get(device) == "passed" for device in ("browser", "computer", "phone")
        )
        report.update(version=installation["version"], status="passed" if success else "failed")
        return report

    passed = True
    with concurrent.futures.ThreadPoolExecutor(max_workers=args.jobs) as pool:
        for future in concurrent.futures.as_completed(pool.submit(check, entry) for entry in selected):
            report = future.result()
            print(json.dumps(report), flush=True)
            passed &= report["status"] in ("passed", "skipped")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
