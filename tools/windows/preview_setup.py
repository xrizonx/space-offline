"""Read-only readiness checks; no installs, patches or network access."""
import hashlib
import json
import os
from pathlib import Path
import sys
import subprocess

ROOT = Path(__file__).resolve().parents[2]
BIN = ROOT / "out/windows-build/x86_64-pc-windows-msvc/release"
REQUIRED = {"eve-offline-server.exe", "eve-server.exe", "eve-bots.exe", "eve-dns.exe", "evecap.exe", "eve-launcher.exe"}


def main():
    try:
        if os.name != "nt" or sys.version_info < (3, 11):
            raise ValueError("Windows and Python 3.11+ required")
        import tkinter
        print("PASS: Python and Tkinter", tkinter.TclVersion)
        report = json.loads((BIN.parents[1] / "validated-build.json").read_text(encoding="utf-8"))
        if (report.get("schema") != 1 or report.get("status") != "passed_requested_steps"
                or report.get("target") != "x86_64-pc-windows-msvc"
                or report.get("same_clean_revision") is not True):
            raise ValueError("Invalid native build receipt")
        for name in ("Launch.cmd", "Setup.cmd", "Prepare-Client.cmd", "WINDOWS-QUICKSTART.md",
                     "tools/windows/client_setup.py", "tools/windows/cachefolder.py", "tools/windows/prepare_content.py",
                     "tools/windows/prepare_bytecode.py", "tools/windows/launcher.py", "tools/windows/portrait_library.py",
                     "tools/windows/client_contracts.py", "tools/windows/native_launcher_smoke.py",
                     "tools/eve_patch.py", "tools/patches/3720952.json", "docs/guides/windows11.md",
                     "docs/guides/windows-agency-compatibility.md"):
            if not (ROOT / name).is_file():
                raise ValueError("Missing preview setup file: " + name)
        entries = report["binaries"]
        if {entry["name"] for entry in entries} != REQUIRED or len(entries) != len(REQUIRED):
            raise ValueError("Unexpected binary receipt")
        for entry in entries:
            path = BIN / entry["name"]
            if path.is_symlink() or getattr(path.lstat(), "st_file_attributes", 0) & 0x400:
                raise ValueError("Linked executable refused")
            with path.open("rb") as stream:
                digest = hashlib.file_digest(stream, "sha256").hexdigest()
            if digest != entry["sha256"] or path.stat().st_size != entry["size_bytes"]:
                raise ValueError("Binary receipt mismatch: " + path.name)
        print(f"PASS: {len(REQUIRED)} executable hashes match the bundled receipt")
        decoder = subprocess.run([str(BIN / "evecap.exe"), "--help"], cwd=ROOT,
                                 check=True, capture_output=True, text=True, timeout=15)
        if not all(flag in decoder.stdout for flag in ("--calls", "--alerts", "--triage")):
            raise ValueError("Packaged capture decoder is missing required diagnostic modes")
        print("PASS: native capture decoder starts and advertises diagnostic modes")
        subprocess.run([sys.executable, "-I", str(ROOT / "tools/windows/native_launcher_smoke.py"), str(BIN / "eve-launcher.exe")], cwd=ROOT, check=True)
        subprocess.run([sys.executable, "-I", str(ROOT / "tools/windows/content_dependencies.py"), "--probe"],
                       cwd=ROOT, check=True)
        print("Build mode:", report.get("build_mode", "unknown"))
        print("Source:", report["source_before"]["revision"])
        print("Next: read WINDOWS-QUICKSTART.md and docs/guides/windows11.md.")
        print("Run Prepare-Client.cmd to plan, prepare and verify your own offline copy, or use the launcher's Prepare content button for data only.")
        if not (ROOT / "out/content/MANIFEST.tsv").is_file():
            print("FIRST RUN: content manifest missing (expected for a fresh download).")
        print("Network adapters may remain connected. Run Launch.cmd for local play; no client egress guarantee.")
        return 0
    except (OSError, ImportError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as exc:
        print("Setup refused:", exc, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
