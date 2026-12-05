"""Compare packaged native plans with the legacy policy; start no game processes."""
import importlib.util
import itertools
from pathlib import Path
import subprocess
import sys

spec = importlib.util.spec_from_file_location("launcher", Path(__file__).with_name("launcher.py"))
launcher = importlib.util.module_from_spec(spec)
spec.loader.exec_module(launcher)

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
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
