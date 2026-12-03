#!/usr/bin/env python3
"""Manual server-only lifecycle smoke test; never opens a real player world."""
import argparse
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_BIN = ROOT / "out/windows-build/x86_64-pc-windows-msvc/release/eve-offline-server.exe"


def local_address():
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as sock:
        sock.bind(("127.0.0.1", 0))
        return f"127.0.0.1:{sock.getsockname()[1]}"


def probe(binary, addr):
    try:
        return subprocess.run([str(binary), "--probe", addr], cwd=ROOT,
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                              timeout=4).returncode == 0
    except subprocess.TimeoutExpired:
        return False


def wait_ready(process, binary, addr, timeout):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError(f"Server exited during startup: {process.returncode}")
        if probe(binary, addr) and process.poll() is None:
            return
        time.sleep(0.5)
    raise RuntimeError("Timed out waiting for VersionExchange greeting")


def run_cycle(binary, directory, cycle, timeout, content=None):
    world = directory / "world.dat"
    stop = directory / f"cycle-{cycle}.stop"
    log = directory / f"cycle-{cycle}.log"
    addr = local_address()
    cmd = [str(binary), "--world", str(world), "--world-accounts",
           "--bind", addr + ",signup=off", "--stop-file", str(stop),
           "--status", str(directory / "status.tsv"),
           "--authored", str(ROOT / "content")]
    if content is not None:
        cmd += ["--content", str(content)]
    with log.open("xb") as output:
        process = subprocess.Popen(cmd, cwd=ROOT, stdout=output,
                                   stderr=subprocess.STDOUT)
        try:
            wait_ready(process, binary, addr, timeout)
            print(f"PASS cycle {cycle}: game protocol greeting", flush=True)
            # This offline edit must be refused at the file lock, BEFORE
            # looking for the deliberately nonexistent synthetic account.
            locked = subprocess.run([str(binary), "--world", str(world),
                                     "--grant", "Smoke Pilot", "gm"], cwd=ROOT,
                                    capture_output=True, text=True,
                                    errors="replace", timeout=15)
            if locked.returncode == 0 or "is locked:" not in (
                    locked.stdout + locked.stderr):
                raise RuntimeError("Concurrent world edit was not refused by the lock")
            print(f"PASS cycle {cycle}: exclusive world lock", flush=True)
            stop.touch(exist_ok=False)
            if process.wait(timeout=timeout) != 0:
                raise RuntimeError("Server returned nonzero during shutdown")
        finally:
            if process.poll() is None:
                # This is a disposable world and only our own child process.
                stop.touch(exist_ok=True)
                try:
                    process.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait(timeout=10)
    report = log.read_text(encoding="utf-8", errors="replace")
    if "[world] save failed:" in report or "[shutdown] world written to" not in report:
        raise RuntimeError("Shutdown/save evidence is missing or reports failure")
    if not world.is_file() or world.stat().st_size == 0 or stop.exists():
        raise RuntimeError("World snapshot or stop-file cleanup failed")
    print(f"PASS cycle {cycle}: graceful shutdown and world snapshot", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=DEFAULT_BIN)
    parser.add_argument("--content", type=Path,
                        help="optional verified bundle; default uses invented server fixtures")
    parser.add_argument("--timeout", type=int, default=120)
    args = parser.parse_args()
    if args.timeout < 5:
        parser.error("--timeout must be at least five seconds")
    binary = args.binary.resolve()
    if not binary.is_file():
        parser.error("server binary missing; run build.py")
    content = args.content.resolve() if args.content is not None else None
    if content is not None and not (content / "MANIFEST.tsv").is_file():
        parser.error("content bundle manifest missing")
    output = ROOT / "out/windows-smoke"
    output.mkdir(parents=True, exist_ok=True)
    directory = Path(tempfile.mkdtemp(prefix="run-", dir=output))
    print(f"Disposable smoke-test data and logs: {directory}", flush=True)
    try:
        run_cycle(binary, directory, 1, args.timeout, content)
        run_cycle(binary, directory, 2, args.timeout, content)
        print("PASS: server reopened the same world after releasing its lock")
        return 0
    except (OSError, RuntimeError, subprocess.SubprocessError) as exc:
        print(f"FAIL: {exc}; inspect logs in {directory}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
