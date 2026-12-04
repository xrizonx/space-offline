"""Prepare and run the native content extractor with pinned, offline wheels."""
import argparse
import hashlib
import os
from pathlib import Path, PurePosixPath
import stat
import subprocess
import sys
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[2]
WHEEL_DIR = ROOT / "out/windows-deps/wheels"
REQUIREMENTS = Path(__file__).with_name("content-requirements.txt")
WHEELS = {
    "pefile-2024.8.26-py3-none-any.whl": "76f8b485dcd3b1bb8166f1128d395fa3d87af26360c2358fb75b80019b957c6f",
    "capstone-5.0.9-py3-none-win_amd64.whl": "732cedbbb56d42e723f14d7af6387f1454194a820b4b96b56d1e53f865ef85d0",
}


def verify_wheels(directory):
    paths = []
    for name, digest in WHEELS.items():
        path = Path(directory) / name
        if (not path.is_file() or path.is_symlink() or
                getattr(path.lstat(), "st_file_attributes", 0) & 0x400):
            raise ValueError(f"Missing or linked content dependency: {name}. "
                             "Extract a complete updated Windows preview, or for a source checkout "
                             "run tools/windows/content_dependencies.py --download.")
        with path.open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != digest:
                raise ValueError(f"Content dependency checksum mismatch: {name}")
        paths.append(path)
    return paths


def download_wheels(directory):
    """Explicit maintainer/build step; no global installation."""
    directory = Path(directory)
    directory.mkdir(parents=True, exist_ok=True)
    subprocess.run([sys.executable, "-I", "-m", "pip", "--isolated", "--disable-pip-version-check",
                    "download", "--no-deps", "--only-binary=:all:", "--require-hashes",
                    "--index-url", "https://pypi.org/simple", "--platform", "win_amd64",
                    "--dest", str(directory), "-r", str(REQUIREMENTS)], check=True, cwd=ROOT)
    return verify_wheels(directory)


def unpack_wheel(path, destination):
    """Only hash-verified wheel payloads are supplied; still reject unsafe entries."""
    with zipfile.ZipFile(path) as archive:
        seen = set()
        for entry in archive.infolist():
            # ZipInfo.filename may normalize separators or truncate NULs.
            # Validate the original central-directory name, not the sanitized alias.
            original = entry.orig_filename
            name = original.rstrip("/")
            rel = PurePosixPath(name)
            if (not name or rel.is_absolute() or ".." in rel.parts or
                    "\\" in name or ":" in name or "\x00" in original or
                    rel.as_posix() != name or
                    any(part.endswith((".", " ")) for part in rel.parts) or
                    stat.S_ISLNK(entry.external_attr >> 16)):
                raise ValueError(f"Unsafe wheel member: {entry.filename!r}")
            folded = name.casefold()
            if folded in seen:
                raise ValueError(f"Duplicate wheel member: {entry.filename!r}")
            seen.add(folded)
            target = destination.joinpath(*rel.parts)
            if entry.is_dir():
                target.mkdir(parents=True, exist_ok=True)
            else:
                target.parent.mkdir(parents=True, exist_ok=True)
                with archive.open(entry) as src, target.open("xb") as dst:
                    import shutil
                    shutil.copyfileobj(src, dst)


# Use a separate process so Windows releases capstone.dll before cleanup.
# -I -S prevents global site-packages and .pth execution; only the verified
# wheel tree is added explicitly. The game client itself is never imported.
WORKER = r"""
import sys, os, runpy, importlib.util, importlib.metadata
from pathlib import Path
site, script, *args = sys.argv[1:]
sys.path.append(site)
os.environ.pop("LIBCAPSTONE_PATH", None)
# The wheel filename/hash and its distribution metadata establish the package
# release. In particular Capstone's generated binding version may differ.
expected = {"pefile": "2024.8.26", "capstone": "5.0.9"}
installed = {d.metadata["Name"].lower(): d.version
             for d in importlib.metadata.distributions(path=[site])}
if installed != expected:
    raise RuntimeError(f"Unexpected verified wheel metadata: {installed!r}; expected {expected!r}")
import pefile, capstone
if not all(Path(m.__file__).resolve().is_relative_to(Path(site).resolve())
           for m in (pefile, capstone)):
    raise RuntimeError("Dependency loaded from outside the verified wheel tree")
print(f"Dependencies: distribution versions {installed}; "
      f"module versions pefile={getattr(pefile, '__version__', 'unknown')}, "
      f"capstone={getattr(capstone, '__version__', 'unknown')}", flush=True)
engine = capstone.Cs(capstone.CS_ARCH_X86, capstone.CS_MODE_64)
engine.detail = True
instructions = list(engine.disasm(b"\x48\x89\xd8", 0))
if (len(instructions) != 1 or instructions[0].mnemonic != "mov"
        or instructions[0].size != 3
        or len(instructions[0].operands) != 2):
    raise RuntimeError("Capstone native DLL x86-64 detail smoke failed")
# PE parser must be available, not just an importable module.
try:
    pefile.PE(data=b"invalid PE fixture", fast_load=True)
except pefile.PEFormatError:
    pass
else:
    raise RuntimeError("pefile invalid PE fixture was unexpectedly accepted")
if args == ["--probe"]:
    spec = importlib.util.spec_from_file_location("content", script)
    module = importlib.util.module_from_spec(spec)
    sys.modules["content"] = module
    spec.loader.exec_module(module)
    module._imp("pyd_schema")
    for reader in module.READERS:
        module._imp(reader)
    sections = module.discover()
    print(f"PASS: pefile {installed['pefile']}, capstone {installed['capstone']}, native disassembly and PE parser, {len(sections)} content sections discovered", flush=True)
else:
    sys.argv = [script, *args]
    runpy.run_path(script, run_name="__main__")
"""


def run_content(args, wheel_dir=WHEEL_DIR):
    if os.name != "nt" or sys.version_info < (3, 11):
        raise ValueError("Native content extraction requires Windows and Python 3.11+ x64.")
    import struct
    if struct.calcsize("P") != 8:
        raise ValueError("Use 64-bit Python for the native Windows content extractor.")
    wheels = verify_wheels(wheel_dir)
    with tempfile.TemporaryDirectory(prefix="space-offline-content-deps-") as temp:
        site = Path(temp)
        for wheel in wheels:
            unpack_wheel(wheel, site)
        result = subprocess.run([sys.executable, "-u", "-I", "-S", "-c", WORKER,
                                 str(site), str(ROOT / "tools/content.py"), *args],
                                cwd=ROOT)
        return result.returncode


def main():
    try:
        args = sys.argv[1:]
        if args == ["--download"]:
            download_wheels(WHEEL_DIR)
            print("PASS: verified Windows content wheels downloaded; no global Python changes.")
            return 0
        if not args:
            print("Use --probe, --download (source checkout only), or content.py arguments.")
            return 2
        return run_content(args)
    except (OSError, ValueError, RuntimeError, zipfile.BadZipFile, subprocess.SubprocessError) as exc:
        print("Native content dependency check failed:", exc, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
