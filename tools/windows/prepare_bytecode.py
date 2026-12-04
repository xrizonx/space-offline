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


def unpack_archive(source, staging, progress=print):
    """Extract inert bytecode with upstream ZIP lookup and Windows path semantics.

    The upstream extractor reads each name through ZipFile.read(name), which
    resolves repeated exact names to the final directory entry. On Windows,
    later case variants also replace earlier ones. Preselect the same winner
    for each Windows output path instead of overwriting files during extraction.
    All entries, including shadowed ones, must have safe names and metadata.
    """
    source, staging = Path(source), Path(staging)
    if (not staging.is_dir() or staging.is_symlink() or
            getattr(staging.lstat(), "st_file_attributes", 0) & 0x400 or any(staging.iterdir())):
        raise ValueError("Bytecode staging directory must be fresh and empty")
    selected = {}
    directories = set()
    duplicate_count = 0
    entries = 0
    total = 0
    with zipfile.ZipFile(source) as archive:
        for info in archive.infolist():
            if not info.filename.endswith(".pyj"):
                continue
            entries += 1
            if entries > MAX_FILES or info.file_size > MAX_MEMBER:
                raise ValueError(f"Client archive exceeds bounded extraction limits: {info.filename!r}")
            try:
                rel = member_path(info.filename)
            except ValueError as exc:
                raise ValueError(f"{exc}: {info.filename!r}") from exc
            mode = info.external_attr >> 16
            if stat.S_ISLNK(mode) or stat.S_IFMT(mode) not in (0, stat.S_IFREG):
                raise ValueError(f"Linked or non-regular client archive member: {info.filename!r}")
            if info.flag_bits & 1:
                raise ValueError(f"Encrypted client archive member: {info.filename!r}")
            folded = rel.as_posix().casefold()
            parents = {parent.as_posix().casefold() for parent in rel.parents
                       if parent != PurePosixPath(".")}
            if folded in directories or any(parent in selected for parent in parents):
                raise ValueError(f"Client archive file/directory collision: {info.filename!r}")
            directories.update(parents)
            if folded in selected:
                previous, _ = selected[folded]
                duplicate_count += 1
                if duplicate_count <= 10:
                    progress(f"Archive duplicate: {previous.filename!r} -> {info.filename!r}; "
                             "using final archive entry (upstream Windows semantics)")
            selected[folded] = (info, rel)
        if not selected:
            raise ValueError("No .pyj members in the selected local code.ccp")
        progress(f"Archive inventory: {entries:,} bytecode entries, {len(selected):,} unique Windows paths, "
                 f"{duplicate_count:,} shadowed duplicates")
        for count, (info, rel) in enumerate(selected.values(), 1):
            try:
                inflater = zlib.decompressobj()
                raw = inflater.decompress(archive.read(info), MAX_MEMBER + 1)
            except (zlib.error, zipfile.BadZipFile, RuntimeError, NotImplementedError) as exc:
                raise ValueError(f"Cannot unpack local bytecode member: {rel.as_posix()} ({info.filename!r})") from exc
            if len(raw) > MAX_MEMBER or not raw or not inflater.eof or inflater.unused_data:
                raise ValueError("Incomplete or oversized client bytecode member: " + rel.as_posix())
            total += len(raw)
            if total > MAX_TOTAL:
                raise ValueError("Client bytecode exceeds total extraction limit")
            target = staging.joinpath(*rel.parts)
            target.parent.mkdir(parents=True, exist_ok=True)
            with target.open("xb") as stream:
                stream.write(raw)
            if count % 1000 == 0:
                progress(f"  Bytecode: {count:,}/{len(selected):,} files unpacked")
    return len(selected)
