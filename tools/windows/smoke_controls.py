#!/usr/bin/env python3
"""Manual native Windows bot/admin ACL and protocol smoke test (no game client)."""
import argparse
import http.client
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import tempfile
import uuid

sys.path.append(str(Path(__file__).resolve().parent))
import smoke

ROOT = smoke.ROOT


def request(address, token=None):
    host, port = address.split(":")
    conn = http.client.HTTPConnection(host, int(port), timeout=5)
    try:
        headers = {} if token is None else {"X-Admin-Token": token}
        conn.request("GET", "/api/status", headers=headers)
        response = conn.getresponse()
        response.read()
        return response.status
    finally:
        conn.close()


def bot_hello(address, token):
    host, port = address.split(":")
    if host != "127.0.0.1":
        raise RuntimeError("Bot control listener is not loopback")
    with socket.create_connection((host, int(port)), timeout=5) as conn:
        conn.settimeout(5)
        conn.sendall(("HELLO " + token + "\n").encode("ascii"))
        with conn.makefile("rb") as lines:
            return lines.readline(64).strip()


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=smoke.DEFAULT_BIN)
    parser.add_argument("--content", type=Path)
    parser.add_argument("--timeout", type=int, default=120)
    args = parser.parse_args()
    if os.name != "nt":
        parser.error("this test requires Windows and real NTFS ACLs")
    if args.timeout < 5:
        parser.error("timeout must be at least 5 seconds")
    binary = args.binary.resolve()
    if not binary.is_file():
        parser.error("build the native server first")
    local = Path(os.environ["LOCALAPPDATA"])
    control = local / ("SpaceOffline-Control-smoke-" + uuid.uuid4().hex)
    if control.exists():
        parser.error("unexpected control directory collision")
    output = ROOT / "out/windows-smoke"
    output.mkdir(parents=True, exist_ok=True)
    run = Path(tempfile.mkdtemp(prefix="controls-", dir=output))
    stop = run / "server.stop"
    world = run / "world.dat"
    game = smoke.local_address()
    admin = smoke.local_address()
    while admin == game:
        admin = smoke.local_address()
    cmd = [str(binary), "--dev", "--world", str(world), "--world-accounts",
           "--bind", game + ",signup=off", "--stop-file", str(stop),
           "--status", str(run / "status.tsv"), "--authored", str(ROOT / "content"),
           "--bot-control", str(control), "--admin", admin]
    if args.content:
        bundle = args.content.resolve()
        if not (bundle / "MANIFEST.tsv").is_file():
            parser.error("content manifest missing")
        cmd += ["--content", str(bundle)]
    proc = None
    try:
        with (run / "server.log").open("xb") as log:
            proc = subprocess.Popen(cmd, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT)
            smoke.wait_ready(proc, binary, game, args.timeout)
            token = (control / "admin.token").read_text(encoding="ascii").strip()
            require(len(token) == 64, "Admin token format")
            require(request(admin) == 401, "Dashboard must refuse no token")
            require(request(admin, "invalid-test-token") == 401, "Dashboard must refuse invalid token")
            require(request(admin, token) == 200, "Dashboard must accept its private token")
            print("PASS: dashboard authentication on loopback")
            addr = (control / "bot-control.addr").read_text(encoding="ascii").strip()
            bot_token = (control / "bot-control.token").read_text(encoding="ascii").strip()
            require(len(bot_token) == 64, "Bot token format")
            require(bot_hello(addr, "invalid-test-token") == b"NO", "Bot link must refuse invalid token")
            require(bot_hello(addr, bot_token) == b"OK", "Bot link must accept its private token")
            print("PASS: authenticated bot-control greeting")
            second_addr = smoke.local_address()
            while second_addr in (game, admin):
                second_addr = smoke.local_address()
            second = [str(binary), "--dev", "--world", str(run / "second.dat"),
                      "--world-accounts", "--bind", second_addr + ",signup=off",
                      "--stop-file", str(run / "second.stop"),
                      "--status", str(run / "second-status.tsv"),
                      "--authored", str(ROOT / "content"), "--bot-control", str(control)]
            if args.content:
                second += ["--content", str(bundle)]
            with (run / "second.log").open("xb") as other_log:
                result = subprocess.run(second, cwd=ROOT, stdout=other_log,
                                        stderr=subprocess.STDOUT, timeout=args.timeout)
            report = (run / "second.log").read_text(encoding="utf-8", errors="replace")
            require(result.returncode != 0 and "control directory is already in use" in report,
                    "Second server must refuse shared control directory")
            print("PASS: exclusive control directory lease")
            stop.touch(exist_ok=False)
            require(proc.wait(timeout=args.timeout) == 0, "Server shutdown failed")
        report = (run / "server.log").read_text(encoding="utf-8", errors="replace")
        require("[world] save failed:" not in report and "[shutdown] world written to" in report,
                "Shutdown/save evidence missing")
        print("PASS: private-control smoke test. Logs:", run)
        return 0
    except (OSError, RuntimeError, subprocess.SubprocessError, http.client.HTTPException) as exc:
        # Deliberately avoid displaying arbitrary exception strings that could
        # contain credentials, e.g. an invalid header value.
        print("FAIL:", type(exc).__name__, "inspect synthetic test logs:", run, file=sys.stderr)
        return 1
    finally:
        if proc is not None and proc.poll() is None:
            try:
                stop.touch(exist_ok=True)
                proc.wait(timeout=10)
            except (OSError, subprocess.TimeoutExpired):
                # Only this disposable test process, never a user's world.
                proc.kill()
                proc.wait(timeout=10)
        # Fresh dedicated test directory only; remove test credentials after exit.
        if control.exists():
            shutil.rmtree(control)


if __name__ == "__main__":
    sys.exit(main())
