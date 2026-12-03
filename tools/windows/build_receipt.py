"""Local build evidence, never a claim about an unexecuted step."""
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import subprocess
import uuid


def utc():
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


def command_text(args, root):
    try:
        return subprocess.check_output(args, cwd=root, stderr=subprocess.DEVNULL,
                                       text=True, encoding="utf-8", errors="replace",
                                       timeout=15).strip()
    except (OSError, subprocess.SubprocessError):
        return None


def source_state(root):
    revision = command_text(["git", "rev-parse", "HEAD"], root)
    dirty = command_text(["git", "status", "--porcelain", "--untracked-files=normal"], root)
    return {"revision": revision, "clean": None if dirty is None else not bool(dirty)}


def hash_binary(path):
    h = hashlib.sha256()
    with path.open("rb") as file:
        for chunk in iter(lambda: file.read(1024 * 1024), b""):
            h.update(chunk)
    return {"name": path.name, "size_bytes": path.stat().st_size, "sha256": h.hexdigest()}


class Receipt:
    def __init__(self, directory, root, target, requested):
        directory.mkdir(parents=True, exist_ok=True)
        self.path = directory / ("build-" + uuid.uuid4().hex + ".json")
        self.data = {
            "schema": 1,
            "started_utc": utc(),
            "target": target,
            "source_before": source_state(root),
            "status": "incomplete",
            "steps": {name: "pending" if enabled else "not_requested"
                      for name, enabled in requested.items()},
            "binaries": [],
        }
        self.write()

    def write(self):
        tmp = self.path.with_suffix(".tmp")
        tmp.write_text(json.dumps(self.data, indent=2, sort_keys=True) + "\n",
                       encoding="utf-8")
        tmp.replace(self.path)

    def step(self, name, operation):
        self.data["steps"][name] = "running"
        self.write()
        try:
            result = operation()
        except BaseException:
            self.data["steps"][name] = "failed"
            self.write()
            raise
        self.data["steps"][name] = "passed"
        self.write()
        return result

    def finish(self, root, success):
        self.data["source_after"] = source_state(root)
        self.data["finished_utc"] = utc()
        self.data["status"] = "passed_requested_steps" if success else "failed"
        self.data["same_clean_revision"] = (
            self.data["source_before"] == self.data["source_after"]
            and self.data["source_before"]["clean"] is True
            and self.data["source_before"]["revision"] is not None)
        self.write()
