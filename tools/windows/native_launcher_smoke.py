"""Compare packaged native plans with the legacy policy; start no game processes."""
import importlib.util
import itertools
from pathlib import Path
import subprocess
import sys
import tempfile
import time

spec = importlib.util.spec_from_file_location("launcher", Path(__file__).with_name("launcher.py"))
launcher = importlib.util.module_from_spec(spec)
spec.loader.exec_module(launcher)

def supervisor_fixture(binary):
    # Real process ownership, not a mock. The child is a bounded native
    # fixture, not the server, and exits 7 only after the stop marker exists.
    with tempfile.TemporaryDirectory(prefix="launcher fixture ") as tmp:
        root = Path(tmp)
        child = launcher.NativeChild(("supervise-fixture", root), binary=binary)
        try:
            deadline = time.monotonic() + 5
            while child.pid is None and child.poll() is None and time.monotonic() < deadline:
                time.sleep(0.05)
            if child.pid is None or child.pid == child.process.pid:
                raise ValueError("Native supervisor did not report actual child PID")
            if (root / "fixture.stop").exists():
                raise ValueError("Unexpected stop marker before request")
            child.request_stop()
            code = child.process.wait(timeout=12)
            if code != 7 or not (root / "fixture.stop").is_file():
                raise ValueError("Native supervisor lost cooperative stop/exit status")
            log = (root / "fixture.log").read_text(encoding="utf-8")
            if "fixture-start" not in log or "fixture-stop" not in log:
                raise ValueError("Native supervisor lost child output")
            # Repeat against existing paths: must refuse without modifying them.
            result = subprocess.run([str(binary), "supervise-fixture", str(root)],
                                    input=b"", capture_output=True, timeout=5)
            if result.returncode == 0 or result.stdout or (root / "fixture.log").read_text(encoding="utf-8") != log:
                raise ValueError("Supervisor did not refuse existing destinations")
        finally:
            child.request_stop()
            child.process.wait(timeout=12)
    print("PASS: real native fixture PID, cooperative shutdown, logs, exit code and collision refusal")


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    stop = launcher.ROOT / "var/windows/marker with spaces.stop"
    private = launcher.ROOT / "private control 雪"
    diag = launcher.ROOT / "private diagnostics"
    cases = 0
    for signup, dev, control, diagnostics in itertools.product(
        (False, True), (False, True), (None, private), (None, diag)
    ):
        fields = (launcher.ROOT, stop, int(signup), int(dev),
                  control if control is not None else "",
                  diagnostics if diagnostics is not None else "")
        if dev and control is None:
            result = subprocess.run([str(binary), "server-plan", *map(str, fields)],
                                    capture_output=True, timeout=10)
            if result.returncode == 0 or result.stdout:
                raise ValueError("Native core accepted unsafe developer plan")
        else:
            expected = launcher.server_args(stop, signup, dev, control, diagnostics)
            launcher.native_core_plan("server-plan", fields, expected, binary=binary)
        cases += 1
    for dev in (False, True):
        expected = launcher.bot_args(private, stop, dev)
        launcher.native_core_plan("bot-plan", (launcher.ROOT, private, stop, int(dev)),
                                  expected, binary=binary)
        cases += 1
    print(f"PASS: {cases} native launcher policy cases (including refused plans)")
    supervisor_fixture(binary)
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
