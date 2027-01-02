"""Run an opt-in test host with fresh per-case data. Never launch the regular app."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
from PIL import Image, ImageStat


def measure(path):
    with Image.open(path) as frame:
        if frame.width > 1920 or frame.height > 1920 or min(frame.size) < 100:
            raise ValueError("unexpected frame dimensions")
        gray = frame.convert("L")
        w, h = gray.size
        body = gray.crop((12, 40, w - 12, h - 12))
        stats = ImageStat.Stat(body)
        white = sum(body.histogram()[248:]) / (body.width * body.height)
        return {"file": path.name, "white": round(white, 5),
                "blank": white > .996 or stats.stddev[0] < 2,
                "sha256": hashlib.sha256(path.read_bytes()).hexdigest()}


def run(host, label, repeats, root):
    data = Path(tempfile.mkdtemp(dir=root, prefix=label + "-"))
    env = dict.fromkeys(("HOME", "CFFIXED_USER_HOME", "TMPDIR", "DOGCODES_TEST_DATA",
                         "USERPROFILE", "APPDATA", "LOCALAPPDATA", "XDG_CONFIG_HOME",
                         "XDG_DATA_HOME", "XDG_CACHE_HOME"), str(data))
    env.update(PATH="/usr/bin:/bin", CASE=label, DOGCODES_REOPENS=str(repeats))
    result = subprocess.run([host], cwd=data, env=env, timeout=30 + repeats * 6,
                            stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
    rows = []
    for i in range(repeats + 1):
        folder = data / f"{label}-{i:02}"
        if folder.is_symlink():
            raise ValueError("invalid frame directory")
        files = sorted(folder.glob("*.png"))
        if len(files) > 240 or any(f.is_symlink() or not f.is_file() for f in files):
            raise ValueError("invalid frame set")
        mark = folder / "reveal.txt"
        reveal = float(mark.read_text()) if mark.is_file() and not mark.is_symlink() and mark.stat().st_size < 64 else None
        frames = [dict(measure(f), time=float(f.stem.split("-",1)[1])) for f in files]
        visible = [f for f in frames if reveal is None or f["time"] >= reveal]
        receipt = f"TEST {label} {i} frames={len(files)} late=false interaction=true closed=true"
        verified = result.returncode == 0 and receipt in result.stderr.splitlines()
        ok = verified and len(visible) >= 2 and not any(f["blank"] for f in visible)
        rows.append(dict(folder=folder.name, reveal=reveal, visible=len(visible), verified=verified, ok=ok, frames=frames))
    return rows


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("host", type=Path, help="dedicated test binary without account services")
    parser.add_argument("--revision", required=True)
    parser.add_argument("--cases", nargs="+", required=True)
    parser.add_argument("--reopens", type=int, default=10)
    args = parser.parse_args()
    if not (0 <= args.reopens <= 30 and 1 <= len(args.cases) <= 12
            and all(re.fullmatch("[a-zA-Z0-9_-]{1,48}", x) for x in args.cases)
            and re.fullmatch("[0-9a-f]{40,64}", args.revision)):
        parser.error("invalid cases, revision or repeat count")
    host = args.host.resolve(strict=True)
    root = Path(tempfile.mkdtemp(prefix="dog-window-"))
    print(root, flush=True)
    rows = [row for label in args.cases for row in run(host, label, args.reopens, root)]
    with host.open("rb") as stream:
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
    report = dict(revision=args.revision, host=digest,
                  runs=rows, frames=sum(len(r["frames"]) for r in rows),
                  verified=sum(r["verified"] for r in rows), passed=sum(r["ok"] for r in rows))
    (root / "report.json").write_text(json.dumps(report, indent=2))
    print({k: v for k, v in report.items() if k != "runs"})
    raise SystemExit(int(report["passed"] != len(rows)))
