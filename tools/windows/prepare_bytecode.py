"""Unpack local code.ccp .pyj members as inert .pyc data into a fresh staging tree."""
from pathlib import Path, PurePosixPath
import re
import stat
import zipfile
import zlib

MAX_MEMBER = 32 * 1024 * 1024
MAX_TOTAL = 2 * 1024 * 1024 * 1024
MAX_FILES = 30000


def member_path(name):
    path = PurePosixPath(name)
    if (not name.endswith(".pyj") or path.is_absolute() or
            path.as_posix() != name or ".." in path.parts or not path.parts):
        raise ValueError("Unsafe client archive member path")
    for part in path.parts:
        if (re.search(r'[\\<>:"|?*\x00-\x1f]', part) or
                part.endswith((".", " ")) or
                re.match(r"(?i)^(con|prn|aux|nul|com[1-9]|lpt[1-9])(?:\.|$)", part)):
            raise ValueError("Client archive member is not a portable Windows path")
    return path.with_suffix(".pyc")


def unpack_archive(source, staging):
    """No imports/execution of bytecode, no writes to the client, no partial publication."""
    source, staging = Path(source), Path(staging)
    if (not staging.is_dir() or staging.is_symlink() or
            getattr(staging.lstat(), "st_file_attributes", 0) & 0x400 or any(staging.iterdir())):
        raise ValueError("Bytecode staging directory must be fresh and empty")
    seen = set()
    total = 0
    with zipfile.ZipFile(source) as archive:
        for info in archive.infolist():
            if not info.filename.endswith(".pyj"):
                continue
            rel = member_path(info.filename)
            folded = rel.as_posix().casefold()
            if folded in seen or stat.S_ISLNK(info.external_attr >> 16):
                raise ValueError("Duplicate or linked client archive member")
            seen.add(folded)
            if len(seen) > MAX_FILES or info.file_size > MAX_MEMBER:
                raise ValueError("Client archive exceeds bounded extraction limits")
            try:
                inflater = zlib.decompressobj()
                raw = inflater.decompress(archive.read(info), MAX_MEMBER + 1)
            except (zlib.error, zipfile.BadZipFile, RuntimeError, NotImplementedError) as exc:
                raise ValueError("Cannot unpack local bytecode member: " + rel.as_posix()) from exc
            if len(raw) > MAX_MEMBER or not raw or not inflater.eof or inflater.unused_data:
                raise ValueError("Incomplete or oversized client bytecode member: " + rel.as_posix())
            total += len(raw)
            if total > MAX_TOTAL:
                raise ValueError("Client bytecode exceeds total extraction limit")
            target = staging.joinpath(*rel.parts)
            target.parent.mkdir(parents=True, exist_ok=True)
            with target.open("xb") as stream:
                stream.write(raw)
    if not seen:
        raise ValueError("No .pyj members in the selected local code.ccp")
    return len(seen)
