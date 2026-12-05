#!/usr/bin/env python3
"""Unpack a bounded audited registry artifact; never extract arbitrary paths."""
import sys
from pathlib import Path, PurePosixPath
import stat
import zipfile
import shutil

MAX_BYTES = 256 * 1024 * 1024
MAX_FILES = 25000

def unpack(source, dest):
    if dest.exists() or dest.is_symlink():
        raise ValueError("Extraction destination must be fresh")
    with zipfile.ZipFile(source) as archive:
        rows = archive.infolist()
        if len(rows) > MAX_FILES or sum(r.file_size for r in rows) > MAX_BYTES:
            raise ValueError("Registry archive exceeds limits")
        seen = set()
        for row in rows:
            name = row.filename
            p = PurePosixPath(name)
            if (not p.parts or p.parts[0] != "windows-registry" or p.is_absolute()
                    or ".." in p.parts or "\\" in name or ":" in name
                    or any(part.endswith((" ", ".")) for part in p.parts)
                    or stat.S_ISLNK(row.external_attr >> 16)
                    or name.rstrip("/").casefold() in seen):
                raise ValueError("Unsafe registry archive entry")
            seen.add(name.rstrip("/").casefold())
        dest.mkdir()
        for row in rows:
            path = dest.joinpath(*PurePosixPath(row.filename).parts)
            if row.is_dir():
                path.mkdir(parents=True, exist_ok=True)
            else:
                path.parent.mkdir(parents=True, exist_ok=True)
                with archive.open(row) as inp, path.open("xb") as out:
                    shutil.copyfileobj(inp, out, 1024 * 1024)

if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("Usage: unpack_registry_artifact.py ZIP FRESH_DESTINATION")
    try:
        unpack(Path(sys.argv[1]), Path(sys.argv[2]))
    except (OSError, ValueError, zipfile.BadZipFile) as exc:
        raise SystemExit(f"Registry extraction refused: {exc}")
