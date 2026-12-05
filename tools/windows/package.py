#!/usr/bin/env python3
"""Package a locally validated Windows preview, including its complete Git source."""
import argparse
import importlib.util
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[2]
TARGET = "x86_64-pc-windows-msvc"
BIN_REL = f"out/windows-build/{TARGET}/release"
REQUIRED = ("eve-offline-server.exe", "eve-server.exe", "eve-bots.exe", "eve-dns.exe", "evecap.exe", "eve-launcher.exe")
STEPS = ("registry", "toolchain", "target_dependency_check", "workspace_check", "release_build", "workspace_tests",
         "python_tests", "private_acl_tests", "bot_control_tests",
         "server_smoke", "controls_smoke", "binary_hashes", "native_launcher_unit", "native_launcher_smoke")
PREVIEW_STEPS = ("registry", "toolchain", "target_dependency_check", "workspace_check",
                 "targeted_tests", "bot_control_tests", "release_build", "python_tests",
                 "server_smoke", "controls_smoke", "binary_hashes", "native_launcher_unit", "native_launcher_smoke")
CENSUS_LINKS = frozenset("tools/census/bin/" + name for name in (
    "chromium", "chromium-browser", "dillo", "firefox", "galeon", "gio",
    "gnome-open", "google-chrome", "kde-open", "kde-open5", "konqueror",
    "mozilla", "netscape", "opera", "sensible-browser", "www-browser",
    "x-www-browser", "xdg-open"))
SPEC = importlib.util.spec_from_file_location("build_receipt", Path(__file__).with_name("build_receipt.py"))
receipt = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(receipt)
LEASE_SPEC = importlib.util.spec_from_file_location("windows_build_lease", Path(__file__).with_name("build_lease.py"))
lease = importlib.util.module_from_spec(LEASE_SPEC)
LEASE_SPEC.loader.exec_module(lease)
DEP_SPEC = importlib.util.spec_from_file_location("content_dependencies", Path(__file__).with_name("content_dependencies.py"))
deps = importlib.util.module_from_spec(DEP_SPEC)
DEP_SPEC.loader.exec_module(deps)


def validate_report(report, state, binary_dir, development_preview=False):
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
    required_steps = PREVIEW_STEPS if development_preview else STEPS
    if development_preview and report.get("build_mode") != "development-preview":
        raise ValueError("An explicit development-preview receipt is required")
    if not isinstance(steps, dict) or any(steps.get(step) != "passed" for step in required_steps):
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


def check_archive(archive, prefix, source_links=False):
    required = {prefix + name for name in ("LICENSE.md", "LICENSE-additions.md", "NOTICE",
                                          "goal.md", "tools/windows/Launch.cmd", "Launch.cmd", "Setup.cmd",
                                          "Launch-Native.cmd", "Build-From-Source.cmd", "Setup-Build.cmd",
                                          "tools/windows/Build-From-Source.ps1", "tools/windows/Setup-Build.ps1",
                                          "tools/windows/unpack_registry_artifact.py", "tools/windows/native_desktop.ps1", "tools/windows/space-offline.ico",
                                          "tools/windows/native_portrait_transport.ps1", "tools/windows/native_cache_transaction.ps1", "tools/windows/Measure-Runtime.ps1", "tools/windows/qualify_native.py",
                                          "Prepare-Client.cmd", "tools/windows/client_setup.py", "tools/windows/cachefolder.py",
                                          "tools/windows/prepare_bytecode.py", "tools/windows/content_dependencies.py",
                                          "tools/windows/content-requirements.txt",
                                          "tools/windows/prepare_content.py",
                                          "tools/windows/preview_setup.py",
                                          "tools/windows/launcher.py", "tools/windows/portrait_library.py",
                                          "tools/windows/client_contracts.py",
                                          "tools/eve_patch.py", "tools/patches/3720952.json",
                                          "docs/guides/windows11.md",
                                          "docs/guides/windows-agency-compatibility.md",
                                          "WINDOWS-QUICKSTART.md", "server/THIRD-PARTY.txt")}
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
        if source_links and relative in CENSUS_LINKS:
            if member.is_dir() or member.file_size != 15 or archive.read(member) != b"../browser-shim":
                raise ValueError("Unexpected Linux census alias")
        elif stat.S_ISLNK(member.external_attr >> 16):
            raise ValueError("Symlink in tracked source archive")
        folded = name.casefold()
        if folded in names:
            raise ValueError("Case-colliding archive paths")
        names.add(folded)
        required.discard(name)
    if required:
        raise ValueError("Archive is missing required source or licensing files")


def package(report_file, destination, development_preview=False):
    binary_dir = ROOT / BIN_REL
    report = json.loads(report_file.read_text(encoding="utf-8"))
    state = receipt.source_state(ROOT)
    revision = validate_report(report, state, binary_dir, development_preview)
    kind = "development-preview" if development_preview else "qualified-preview"
    stem = "space-offline-windows11-" + kind + "-" + revision[:12]
    prefix = stem + "/"
    destination.mkdir(parents=True, exist_ok=True)
    output = destination / (stem + ".zip")
    if output.exists():
        raise ValueError("Package already exists; use another destination")
    with tempfile.TemporaryDirectory(prefix=".package-", dir=destination) as temp:
        staging = Path(temp) / "preview.zip"
        tracked = Path(temp) / "tracked.zip"
        source = Path(temp) / "complete-source.tar.gz"
        # CI probes the exact pinned wheels before compiling. Reuse only after
        # checking hashes; local builders can explicitly acquire them if absent.
        if deps.WHEEL_DIR.exists():
            wheels = deps.verify_wheels(deps.WHEEL_DIR)
        else:
            wheels = deps.download_wheels(Path(temp) / "wheels")
        subprocess.run(["git", "archive", "--format=zip", "--prefix=" + prefix,
                        "--output=" + str(tracked), revision], cwd=ROOT, check=True)
        subprocess.run(["git", "archive", "--format=tar.gz", "--prefix=" + prefix,
                        "--output=" + str(source), revision], cwd=ROOT, check=True)
        with zipfile.ZipFile(tracked) as original, zipfile.ZipFile(
                staging, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as archive:
            check_archive(original, prefix, source_links=True)
            for member in original.infolist():
                if member.filename[len(prefix):] in CENSUS_LINKS:
                    continue
                if member.is_dir():
                    archive.writestr(member, b"")
                else:
                    with original.open(member) as inp, archive.open(member, "w") as out:
                        shutil.copyfileobj(inp, out)
            archive.write(source, prefix + "complete-source.tar.gz")
        with zipfile.ZipFile(staging, "a", compression=zipfile.ZIP_DEFLATED,
                             compresslevel=6) as archive:
            check_archive(archive, prefix)
            for name in REQUIRED:
                archive.write(binary_dir / name, prefix + BIN_REL + "/" + name)
            for wheel in wheels:
                archive.write(wheel, prefix + "out/windows-deps/wheels/" + wheel.name)
            archive.writestr(prefix + "out/windows-build/validated-build.json",
                             json.dumps(report, indent=2, sort_keys=True) + "\n")
            archive.writestr(prefix + "WINDOWS-PREVIEW.txt",
                             "Space Offline - modified by xrizonx (2026-12-04) Windows 11 " + kind + "\n"
                             + ("DEVELOPMENT ONLY: targeted tests and smokes passed; full suite NOT run.\n"
                                if development_preview else "Full workspace qualification gates passed.\n")
                             + "Complete corresponding source: complete-source.tar.gz\n"
                             "Run Setup.cmd for preparation; Launch-Native.cmd for the Python-free desktop preview.\n"
                             "Build-From-Source.cmd is the source build entrypoint; see the guide.\n"
                             "Source revision: " + revision + "\n"
                             "Native build receipt: out/windows-build/validated-build.json\n"
                             "Requires 64-bit Python 3.11+ with tkinter; content dependencies bundled; no client data included.\n"
                             "Read docs/guides/windows11.md before launching.\n"
                             "Use a trusted Windows host/VM; network adapters may remain connected.\n"
                             "Passing build and smoke checks does not establish gameplay or isolation.\n"
                             "Noncommercial license and required notices: LICENSE.md, LICENSE-additions.md, NOTICE.\n")
        if receipt.source_state(ROOT) != state:
            raise ValueError("Source changed while packaging")
        validate_report(report, state, binary_dir, development_preview)
        # Check archived bytes too, not merely the current files on disk.
        with zipfile.ZipFile(staging) as archive:
            import hashlib
            for name, digest in deps.WHEELS.items():
                if hashlib.sha256(archive.read(prefix + "out/windows-deps/wheels/" + name)).hexdigest() != digest:
                    raise ValueError("Archived content dependency checksum mismatch: " + name)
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
    checksum = output.with_suffix(".zip.sha256")
    checksum.write_text(receipt.hash_binary(output)["sha256"] + "  " + output.name + "\n",
                        encoding="ascii")
    return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--development-preview", action="store_true", help="explicit development-only packaging mode")
    parser.add_argument("--receipt", type=Path, required=True)
    parser.add_argument("--destination", type=Path, default=ROOT / "out/windows-dist")
    args = parser.parse_args()
    try:
        with lease.hold(ROOT / "out/windows-build"):
            path = package(args.receipt.resolve(), args.destination.resolve(), args.development_preview)
        print("Development preview ZIP:" if args.development_preview else "Qualified preview ZIP:", path)
        print("SHA-256:", receipt.hash_binary(path)["sha256"])
        return 0
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError, zipfile.BadZipFile) as exc:
        print("Packaging refused:", exc, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
