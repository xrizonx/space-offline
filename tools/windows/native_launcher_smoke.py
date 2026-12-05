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


def portrait_fixture(binary):
    import http.client
    with tempfile.TemporaryDirectory(prefix="native portraits ") as tmp:
        root = Path(tmp)
        folder, bundle, world = root / "library", root / "bundle", root / "world.dat"
        folder.mkdir()
        (bundle / "agents").mkdir(parents=True)
        (bundle / "agents/agents.tsv").write_text("#agent_id\tlevel\n3020089\t1\n3020090\t2\n3020091\t1\n3020092\t1\n3020093\t1\n", encoding="utf-8")
        world.write_text("eve-offline-world 2\ncharacter\t90000001\t1000\t42\tPilot\ncharacter\t90000002\t1001\t-\tUnowned\n", encoding="utf-8")
        jpg = b"\xff\xd8\xffsynthetic\xff\xd9"
        png = b"\x89PNG\r\n\x1a\nsyntheticIEND\xaeB\x60\x82"
        for name, data in (("3020089_128.jpg", jpg), ("3020090.png", png),
                           ("3020091.jpg", b"bad"), ("9999999.jpg", jpg),
                           ("90000001_256.jpg", jpg), ("90000002.jpg", jpg),
                           ("3020089_77.jpg", jpg)):
            (folder / name).write_bytes(data)
        (folder / "3020092").mkdir()
        (folder / "3020092/64.jpg").write_bytes(jpg)
        for name in ("a", "雪"):
            (folder / name).mkdir()
            (folder / name / "3020093_128.jpeg").write_bytes(jpg)
        original = launcher.portraits.Library(folder, launcher.portraits.agent_ids(bundle), launcher.portraits.player_ids(world))
        native = launcher.native_portrait_library(folder, bundle, world, binary=binary)
        if native.stats != original.stats or native.index != original.index:
            raise ValueError("Native portrait index differs from Python reference")
        service = launcher.portraits.PortraitService(native, 0)
        try:
            conn = http.client.HTTPConnection("127.0.0.1", service.port, timeout=5)
            try:
                for route, expected in (("/Character/90000001_256.jpg", 200),
                                        ("/Character/3020092_64.jpg", 200),
                                        ("/Character/3020093_128.jpg", 404)):
                    conn.request("GET", route)
                    response = conn.getresponse()
                    if response.status != expected:
                        raise ValueError("Native portrait index HTTP mismatch")
                    response.read()
            finally:
                conn.close()
        finally:
            service.stop()
            service.thread.join(7)
        if service.alive():
            raise ValueError("Portrait listener failed to stop")
    print("PASS: native portrait index matches legacy coverage, paths and HTTP results")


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
    portrait_fixture(binary)
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
