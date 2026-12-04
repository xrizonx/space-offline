#!/usr/bin/env python3
"""Package a locally validated Windows preview, including its complete Git source."""
import argparse
import importlib.util
import json
import os
from pathlib import Path, PurePosixPath
import re
import stat
import subprocess
import sys
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[2]
TARGET = "x86_64-pc-windows-msvc"
BIN_REL = f"out/windows-build/{TARGET}/release"
REQUIRED = ("eve-offline-server.exe", "eve-server.exe", "eve-bots.exe", "eve-dns.exe")
STEPS = ("registry", "toolchain", "target_dependency_check", "workspace_check", "release_build", "workspace_tests",
         "python_tests", "private_acl_tests", "bot_control_tests",
         "server_smoke", "controls_smoke", "binary_hashes")
SPEC = importlib.util.spec_from_file_location("build_receipt", Path(__file__).with_name("build_receipt.py"))
receipt = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(receipt)
LEASE_SPEC = importlib.util.spec_from_file_location("windows_build_lease", Path(__file__).with_name("build_lease.py"))
lease = importlib.util.module_from_spec(LEASE_SPEC)
LEASE_SPEC.loader.exec_module(lease)


def validate_report(report, state, binary_dir):
    if not isinstance(report, dict) or report.get("schema") != 1:
        raise ValueError("Unknown build receipt format")
    revision = state.get("revision")
    if not isinstance(revision, str) or not re.fullmatch(r"[0-9a-f]{40}", revision):
        raise ValueError("Packaging requires a Git checkout")
    if (state.get("clean") is not True or report.get("same_clean_revision") is not True
            or report.get("source_before") != state or report.get("source_after") != state):
        raise ValueError("Build receipt does not match the current clean revision")
    if report.get("target") != TARGET or report.get("status") != "passed_requested_steps":
        raise ValueError("A successful native Windows build is required")
    steps = report.get("steps", {})
    if not isinstance(steps, dict) or any(steps.get(step) != "passed" for step in STEPS):
        raise ValueError("All build, workspace, Python and both smoke tests must pass")
    entries = report.get("binaries", [])
    if not isinstance(entries, list) or len(entries) != len(REQUIRED):
        raise ValueError("Build receipt must identify all required binaries")
    if any(not isinstance(entry, dict) for entry in entries):
        raise ValueError("Invalid binary receipt")
    by_name = {entry.get("name"): entry for entry in entries}
    if set(by_name) != set(REQUIRED):
        raise ValueError("Unexpected binaries in receipt")
    for name in REQUIRED:
        path = binary_dir / name
        if path.is_symlink() or not path.is_file() or getattr(path.lstat(), "st_file_attributes", 0) & 0x400:
            raise ValueError(f"Missing or linked executable: {name}")
        if receipt.hash_binary(path) != by_name[name]:
            raise ValueError(f"Executable does not match validated receipt: {name}")
    return revision


def check_archive(archive, prefix):
    required = {prefix + name for name in ("LICENSE.md", "LICENSE-additions.md", "NOTICE",
                                          "goal.md", "tools/windows/Launch.cmd",
                                          "server/THIRD-PARTY.txt")}
    names = set()
    for member in archive.infolist():
        name = member.filename
        if not name.startswith(prefix):
            raise ValueError("Unexpected archive prefix")
        relative = name[len(prefix):]
        if not relative and member.is_dir():
            continue
        path = PurePosixPath(relative)
        if (path.is_absolute() or ".." in path.parts or "\\" in relative
                or not path.parts or ":" in relative):
            raise ValueError("Unsafe archive member")
        if path.parts[0].casefold() in {"out", "var", "logs", "tmp", ".git", "captures", "resfiles", "tq-offline"}:
            raise ValueError("Unexpected runtime data in tracked source archive")
        if stat.S_ISLNK(member.external_attr >> 16):
            raise ValueError("Symlink in tracked source archive")
        folded = name.casefold()
        if folded in names:
            raise ValueError("Case-colliding archive paths")
        names.add(folded)
        required.discard(name)
    if required:
        raise ValueError("Archive is missing required source or licensing files")


def package(report_file, destination):
    binary_dir = ROOT / BIN_REL
    report = json.loads(report_file.read_text(encoding="utf-8"))
    state = receipt.source_state(ROOT)
    revision = validate_report(report, state, binary_dir)
    stem = "space-offline-windows11-preview-" + revision[:12]
    prefix = stem + "/"
    destination.mkdir(parents=True, exist_ok=True)
    output = destination / (stem + ".zip")
    if output.exists():
        raise ValueError("Package already exists; use another destination")
    with tempfile.TemporaryDirectory(prefix=".package-", dir=destination) as temp:
        staging = Path(temp) / "preview.zip"
        subprocess.run(["git", "archive", "--format=zip", "--prefix=" + prefix,
                        "--output=" + str(staging), revision], cwd=ROOT, check=True)
        with zipfile.ZipFile(staging, "a", compression=zipfile.ZIP_DEFLATED,
                             compresslevel=6) as archive:
            check_archive(archive, prefix)
            for name in REQUIRED:
                archive.write(binary_dir / name, prefix + BIN_REL + "/" + name)
            archive.writestr(prefix + "out/windows-build/validated-build.json",
                             json.dumps(report, indent=2, sort_keys=True) + "\n")
            archive.writestr(prefix + "WINDOWS-PREVIEW.txt",
                             "Space Offline - modified Windows 11 preview (xrizonx windows11-port)\n"
                             "Source revision: " + revision + "\n"
                             "Native build receipt: out/windows-build/validated-build.json\n"
                             "Requires Python 3.11+ with tkinter; no client or extracted data included.\n"
                             "Read docs/guides/windows11.md before launching.\n"
                             "Only use a trusted, physically disconnected Windows host/VM.\n"
                             "Passing build and smoke checks does not establish gameplay or isolation.\n"
                             "Noncommercial license and required notices: LICENSE.md, LICENSE-additions.md, NOTICE.\n")
        if receipt.source_state(ROOT) != state:
            raise ValueError("Source changed while packaging")
        validate_report(report, state, binary_dir)
        # Check archived bytes too, not merely the current files on disk.
        with zipfile.ZipFile(staging) as archive:
            import hashlib
            for entry in report["binaries"]:
                h = hashlib.sha256()
                with archive.open(prefix + BIN_REL + "/" + entry["name"]) as stream:
                    for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                        h.update(chunk)
                if h.hexdigest() != entry["sha256"]:
                    raise ValueError("Archived executable does not match the receipt")
        if output.exists():
            raise ValueError("Package appeared during creation")
        staging.rename(output)
    return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--receipt", type=Path, required=True)
    parser.add_argument("--destination", type=Path, default=ROOT / "out/windows-dist")
    args = parser.parse_args()
    try:
        with lease.hold(ROOT / "out/windows-build"):
            path = package(args.receipt.resolve(), args.destination.resolve())
        print("Validated preview ZIP:", path)
        print("SHA-256:", receipt.hash_binary(path)["sha256"])
        return 0
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError, zipfile.BadZipFile) as exc:
        print("Packaging refused:", exc, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
