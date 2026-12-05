"""Read-only symbol evidence from the operator's pinned client archive.
Never execute code, copy bytecode out, or make a client change.
"""
import argparse
import hashlib
from pathlib import Path
import re
import sys
import zipfile
import zlib

MAX_MEMBER = 32 * 1024 * 1024
MAX_TOTAL = 2 * 1024 * 1024 * 1024
MAX_FILES = 30000
TOKENS = (b"carbon.io", b"carbonio", b"watermark", b"branding", b"showlogo",
          b"pictures/characters", b"getpaperdolldata", b"getpaperdollportraitdatafor",
          b"createcharacterwithdoll", b"getportraitsettings", b"getcachedsceneportrait",
          b"islocatoragent")
MAX_HITS = 300


def scan(path):
    total = 0
    hits = []
    with zipfile.ZipFile(path) as archive:
        members = {}
        for entry in archive.infolist():
            if entry.filename.endswith(".pyj"):
                if entry.file_size > MAX_MEMBER or entry.flag_bits & 1:
                    raise ValueError("Unsupported or oversized bytecode entry")
                members[entry.filename.casefold()] = entry
                if len(members) > MAX_FILES:
                    raise ValueError("Too many bytecode members")
        for entry in members.values():
            inflater = zlib.decompressobj()
            raw = inflater.decompress(archive.read(entry), MAX_MEMBER + 1)
            if len(raw) > MAX_MEMBER or not inflater.eof or inflater.unused_data:
                raise ValueError("Incomplete or oversized bytecode member")
            total += len(raw)
            if total > MAX_TOTAL:
                raise ValueError("Archive inspection budget exceeded")
            folded = raw.lower()
            found = [token.decode("ascii") for token in TOKENS if token in folded]
            if found:
                name = re.sub(r"[^A-Za-z0-9_./-]", "?", entry.filename)
                hits.append((name, found))
    return len(members), hits


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    args = parser.parse_args()
    try:
        count, hits = scan(args.archive)
        with args.archive.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        print("Local client compatibility symbol report (read-only)")
        print("Archive SHA-256:", digest)
        print("Bytecode members inspected:", count)
        print("Matching modules:", len(hits))
        for name, tokens in hits[:MAX_HITS]:
            print(name + "\t" + ", ".join(tokens))
        if len(hits) > MAX_HITS:
            print("Report truncated:", len(hits) - MAX_HITS, "additional matching modules")
        print("Matches identify candidates only, not a verified cosmetic switch or rendering contract.")
        return 0
    except (OSError, ValueError, RuntimeError, zipfile.BadZipFile, zlib.error) as exc:
        print("Inspection failed:", exc, file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
