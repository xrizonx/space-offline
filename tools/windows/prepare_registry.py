#!/usr/bin/env python3
"""Stage only the audited distro crates from a trusted, already exported registry."""
import argparse
import importlib.util
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
DEFAULT = ROOT / "out/windows-registry"
SPEC = importlib.util.spec_from_file_location("space_offline_check_deps", ROOT / "tools/check_deps.py")
deps = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(deps)


def approved_names(root=ROOT):
    rows, problems = deps.parse_allow((root / "server/deps.allow").read_text(encoding="utf-8"))
    if problems:
        raise ValueError("Invalid dependency allowlist")
    names = []
    for row in rows:
        name = row["name"] + "-" + row["version"]
        if not re.fullmatch(r"[A-Za-z0-9_-]+-[0-9][A-Za-z0-9._+-]*", name):
            raise ValueError("Invalid dependency directory name")
        names.append(name)
    if not names or len(set(names)) != len(names):
        raise ValueError("Missing or duplicate dependency names")
    return names


def regular_tree(path):
    """Refuse links, Windows reparse points and special files before copying."""
    info = path.lstat()
    if stat.S_ISLNK(info.st_mode) or getattr(info, "st_file_attributes", 0) & 0x400:
        raise ValueError(f"Registry contains a link/reparse point: {path.name}")
    if stat.S_ISDIR(info.st_mode):
        for child in path.iterdir():
            regular_tree(child)
    elif not stat.S_ISREG(info.st_mode):
        raise ValueError(f"Registry contains a special file: {path.name}")


def verify(path):
    regular_tree(path)
    subprocess.run([sys.executable, "-I", str(ROOT / "tools/check_deps.py"),
                    "--registry", str(path)], cwd=ROOT, check=True)


def stage(source, destination):
    source = Path(source).absolute()
    destination = Path(destination).absolute()
    if (not source.is_dir() or source.is_symlink()
            or getattr(source.lstat(), "st_file_attributes", 0) & 0x400):
        raise ValueError("Source must be an exported registry directory")
    if destination.exists() or destination.is_symlink():
        raise ValueError("Destination already exists; verify it or choose a new directory")
    src, dst = source.resolve(), destination.resolve()
    if src == dst or src in dst.parents or dst in src.parents:
        raise ValueError("Source and destination must be separate directories")
    names = approved_names()
    for name in names:
        crate = source / name
        if not crate.is_dir():
            raise ValueError(f"Missing approved crate: {name}")
        regular_tree(crate)
    destination.parent.mkdir(parents=True, exist_ok=True)
    temp = Path(tempfile.mkdtemp(prefix=destination.name + ".staging-", dir=destination.parent))
    try:
        for name in names:
            shutil.copytree(source / name, temp / name)
        verify(temp)
        # Never intentionally replace an existing registry. Only the one
        # invoking operator may write to this trusted local parent.
        if destination.exists() or destination.is_symlink():
            raise ValueError("Destination appeared during staging")
        temp.rename(destination)
    finally:
        if temp.exists():
            shutil.rmtree(temp)
    return destination


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, help="already exported apt registry")
    parser.add_argument("--destination", type=Path, default=DEFAULT)
    parser.add_argument("--check", action="store_true", help="verify an existing destination without copying")
    args = parser.parse_args()
    if bool(args.source) == args.check:
        parser.error("choose exactly one of --source or --check")
    try:
        if args.check:
            verify(args.destination.absolute())
            print("PASS: audited dependency registry")
        else:
            print("Verified registry:", stage(args.source, args.destination))
        return 0
    except (OSError, ValueError, subprocess.SubprocessError) as exc:
        print("Registry preparation failed:", exc, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
