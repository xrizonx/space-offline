#!/usr/bin/env python3
"""Manual, offline Windows x64 workspace build; never installs dependencies."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
TARGET = "x86_64-pc-windows-msvc"


def run(args, cwd=ROOT):
    subprocess.run(args, cwd=cwd, check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--registry", type=Path, default=ROOT / "out/windows-registry")
    parser.add_argument("--registry-source", type=Path, help="stage approved crates from an exported registry first")
    parser.add_argument("--jobs", type=int, default=min(4, os.cpu_count() or 1))
    parser.add_argument("--test", action="store_true", help="also run the workspace tests")
    parser.add_argument("--smoke", action="store_true", help="run isolated server lifecycle smoke test")
    parser.add_argument("--smoke-controls", action="store_true", help="run private Windows controls smoke test")
    args = parser.parse_args()
    if os.name != "nt":
        parser.error("run on Windows with the MSVC Rust toolchain")
    if sys.version_info < (3, 11):
        parser.error("Python 3.11 or newer required")
    if args.jobs < 1:
        parser.error("--jobs must be positive")
    registry = args.registry.absolute()
    try:
        if args.registry_source is not None:
            run([sys.executable, "-I", str(ROOT / "tools/windows/prepare_registry.py"),
                 "--source", str(args.registry_source), "--destination", str(registry)])
        if not registry.is_dir():
            raise RuntimeError("missing verified distro registry; see docs/guides/windows11.md")
        run([sys.executable, "-I", str(ROOT / "tools/windows/prepare_registry.py"),
             "--check", "--destination", str(registry)])
        run(["rustc", "-V"])
        run(["cargo", "-V"])
        out = ROOT / "out/windows-build"
        out.mkdir(parents=True, exist_ok=True)
        config = out / "registry.toml"
        config.write_text("[source.distro]\ndirectory = " +
                          json.dumps(registry.as_posix(), ensure_ascii=False) +
                          "\n[net]\noffline = true\n", encoding="utf-8")
        common = ["cargo", "--config", str(config)]
        flags = ["--locked", "--offline", "--workspace", "--target", TARGET,
                 "--target-dir", str(out), "--jobs", str(args.jobs)]
        run(common + ["build", "--release"] + flags, ROOT / "server")
        if args.test:
            run(common + ["test"] + flags, ROOT / "server")
        binary = out / TARGET / "release"
        required = ["eve-offline-server.exe", "eve-server.exe", "eve-bots.exe",
                    "eve-dns.exe"]
        missing = [name for name in required if not (binary / name).is_file()]
        if missing:
            raise RuntimeError("missing binaries: " + ", ".join(missing))
        print("Windows binaries:", binary)
        if args.test:
            for test in ("test_launcher.py", "test_smoke.py", "test_isolation.py", "test_registry.py"):
                run([sys.executable, "-I", str(ROOT / "tools/windows" / test)])
            for test in ("test_content.py", "test_check_deps.py"):
                run([sys.executable, "-I", str(ROOT / "tools" / test)])
        if args.smoke:
            run([sys.executable, "-I", str(ROOT / "tools/windows/smoke.py"),
                 "--binary", str(binary / "eve-offline-server.exe")])
        if args.smoke_controls:
            run([sys.executable, "-I", str(ROOT / "tools/windows/smoke_controls.py"),
                 "--binary", str(binary / "eve-offline-server.exe")])
        return 0
    except (OSError, subprocess.CalledProcessError, RuntimeError) as exc:
        print("Windows build failed:", exc, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
