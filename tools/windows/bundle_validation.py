"""Local bundle provenance checks, shared by the Windows operator tools."""
import hashlib
from pathlib import Path, PurePosixPath
import re


def safe_file(root, rel):
    if not isinstance(rel, str) or not rel or "\\" in rel or ":" in rel:
        raise ValueError("Invalid relative manifest path")
    path = PurePosixPath(rel)
    if path.is_absolute() or ".." in path.parts or path.as_posix() != rel:
        raise ValueError("Invalid relative manifest path")
    root = Path(root).resolve()
    current = root
    for part in path.parts:
        current = current / part
        if current.is_symlink() or getattr(current.lstat(), "st_file_attributes", 0) & 0x400:
            raise ValueError("Linked manifest path refused")
    if not current.is_file():
        raise ValueError("Manifest file is missing")
    return current


def digest(path, algorithm):
    h = hashlib.new(algorithm, usedforsecurity=(algorithm != "md5"))
    with path.open("rb") as file:
        for block in iter(lambda: file.read(1024 * 1024), b""):
            h.update(block)
    return h.hexdigest()


def verify_paths(bundle, files):
    seen = set()
    for rel, count, checksum, _ in files:
        key = rel.casefold()
        if key in seen or type(count) is not int or count < 0 or not re.fullmatch(r"[0-9a-f]{64}", checksum):
            raise ValueError("Duplicate or malformed content manifest file record")
        seen.add(key)
        safe_file(bundle, rel)


def verify_inputs(root, inputs):
    for rel, checksum in inputs.items():
        if not re.fullmatch(r"[0-9a-f]{64}", checksum):
            raise ValueError("Invalid authored input digest")
        if digest(safe_file(root, rel), "sha256") != checksum:
            raise ValueError("An authored input changed; re-extract the content bundle")


def verify_sources(root, client, sources):
    """Compare the recorded resource MD5s with the selected local index.
    
    This is an index/provenance check, not a complete cache-integrity scan;
    the operator's full content.py --check is separate.
    """
    index = {}
    with (client / "resfileindex.txt").open(encoding="utf-8", errors="strict") as file:
        for line in file:
            fields = line.strip().split(",")
            if len(fields) >= 5 and fields[0] in sources:
                if fields[0] in index:
                    raise ValueError("Duplicate resource index entry")
                index[fields[0]] = (fields[1], fields[2])
    for resource, checksum in sources.items():
        if not re.fullmatch(r"[0-9a-fA-F]{32}", checksum):
            raise ValueError("Invalid resource digest")
        if resource.startswith("pyc:"):
            path = safe_file(root / "out/pyc", resource[4:])
            if digest(path, "md5") != checksum.lower():
                raise ValueError("Unpacked client code changed; re-extract")
        else:
            entry = index.get(resource)
            if entry is None or entry[1].lower() != checksum.lower():
                raise ValueError("Selected client resource index differs from the bundle")
            safe_file(client.parent / "ResFiles", entry[0])
