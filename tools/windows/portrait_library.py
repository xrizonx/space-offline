"""Read-only local NPC portrait library; never downloads or modifies client files."""
import argparse
import collections
import csv
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
import re
import stat
import socket
import threading
from urllib.parse import urlsplit, parse_qs

ROOT = Path(__file__).resolve().parents[2]
MAX_BYTES = 8 * 1024 * 1024
SIZES = {16, 32, 64, 128, 256, 512, 1024}
FILE = re.compile(r"([1-9][0-9]{0,18})(?:_([0-9]{1,4}))?\.(jpg|jpeg|png)", re.I)
SIZE_FILE = re.compile(r"([0-9]{1,4})\.(jpg|jpeg|png)", re.I)
LEGACY = re.compile(r"/Character/([1-9][0-9]{0,18})_([0-9]{1,4})\.(jpg|jpeg|png)", re.I)
MODERN = re.compile(r"/characters/([1-9][0-9]{0,18})/portrait", re.I)


def linked(path):
    info = path.lstat()
    return stat.S_ISLNK(info.st_mode) or bool(getattr(info, "st_file_attributes", 0) & 0x400)


def safe_root(path):
    path = Path(path).absolute()
    for part in (*reversed(path.parents), path):
        if linked(part):
            raise ValueError("Linked directory or file refused: " + str(part))
    if not path.is_dir():
        raise ValueError("Portrait root must be a directory")
    return path


def agent_ids(bundle):
    with (Path(bundle) / "agents/agents.tsv").open(encoding="utf-8-sig", newline="") as stream:
        header = stream.readline().rstrip("\r\n").lstrip("#").split("\t")
        if "agent_id" not in header:
            raise ValueError("Missing agent_id column in installed bundle")
        idx = header.index("agent_id")
        ids = set()
        for line in csv.reader(stream, delimiter="\t"):
            if not line or line[0].startswith("#"):
                continue
            if len(line) != len(header):
                raise ValueError("Malformed agent row")
            ids.add(int(line[idx]))
        if not ids:
            raise ValueError("No installed agent IDs")
        return ids


def player_ids(world):
    """Read only owned character records from the selected, stopped world."""
    if world is None or not Path(world).exists():
        return set()
    path = Path(world)
    safe_root(path.parent)
    if linked(path) or not path.is_file():
        raise ValueError("Linked or nonregular world file refused")
    result = set()
    with path.open(encoding="utf-8", newline="") as stream:
        header = stream.readline().split()
        if len(header) < 2 or header[0] != "eve-offline-world" or header[1] != "2":
            raise ValueError("Unrecognized world roster format")
        for line in stream:
            if not line.startswith("character\t"):
                continue
            fields = line.rstrip("\r\n").split("\t")
            if len(fields) < 5:
                raise ValueError("Malformed character record")
            if fields[3] != "-":
                ident, owner = int(fields[1]), int(fields[3])
                if ident <= 0 or owner <= 0:
                    raise ValueError("Malformed owned character ID")
                result.add(ident)
    return result


def image_bytes(path, fmt):
    if linked(path) or not path.is_file():
        raise ValueError("Linked/nonregular image refused")
    with path.open("rb") as stream:
        data = stream.read(MAX_BYTES + 1)
    if len(data) > MAX_BYTES:
        raise ValueError("Oversized image")
    if fmt == "jpg":
        valid = data.startswith(b"\xff\xd8\xff") and data.endswith(b"\xff\xd9")
    else:
        valid = data.startswith(b"\x89PNG\r\n\x1a\n") and data.endswith(b"IEND\xaeB\x60\x82")
    if not valid:
        raise ValueError("Unexpected image signature")
    return data


class Library:
    def __init__(self, root, ids, pilots=()):
        npc_ids = set(ids)
        pilot_ids = set(pilots) - npc_ids
        ids = npc_ids | pilot_ids
        self.root = safe_root(root)
        self.index = {}
        self.duplicates = set()
        self.stats = collections.Counter()
        import os
        for directory, dirs, files in os.walk(self.root, followlinks=False):
            here = Path(directory)
            dirs[:] = sorted(d for d in dirs if not linked(here / d))
            for name in sorted(files):
                path = here / name
                match = FILE.fullmatch(name)
                if match:
                    aid, size, fmt = match.groups()
                else:
                    size_match = SIZE_FILE.fullmatch(name)
                    if not size_match or not here.name.isascii() or not here.name.isdecimal():
                        continue
                    aid = here.name
                    size, fmt = size_match.groups()
                aid, size = int(aid), int(size) if size else None
                # A numeric parent is an explicit ID directory for size-only files.
                if match and match.group(2) is None and aid in SIZES and here.name.isascii() and here.name.isdecimal():
                    aid, size = int(here.name), aid
                if aid not in ids:
                    self.stats["unknown_id"] += 1
                    continue
                if size is not None and size not in SIZES:
                    self.stats["unsupported_size"] += 1
                    continue
                fmt = "jpg" if fmt.lower() in ("jpg", "jpeg") else "png"
                try:
                    image_bytes(path, fmt)
                except (OSError, ValueError):
                    self.stats["invalid"] += 1
                    continue
                key = (aid, size, fmt)
                if key in self.duplicates or key in self.index:
                    self.index.pop(key, None)
                    self.duplicates.add(key)
                    self.stats["duplicate"] += 1
                    continue
                self.index[key] = path
        self.stats["images"] = len(self.index)
        matched = {key[0] for key in self.index}
        self.stats["agents"] = len(matched & npc_ids)
        self.stats["missing_agents"] = len(npc_ids - matched)
        self.stats["players"] = len(matched & pilot_ids)
        self.stats["missing_players"] = len(pilot_ids - matched)

    def find(self, aid, size, formats):
        if size not in SIZES:
            return None
        for candidate_size in (size, None):
            for fmt in formats:
                path = self.index.get((aid, candidate_size, fmt))
                if path is not None:
                    # Recheck the chain in case the operator changed the folder.
                    try:
                        for parent in (path.parent, *path.parent.parents):
                            if linked(parent):
                                raise ValueError("Linked image parent")
                        return fmt, image_bytes(path, fmt)
                    except (OSError, ValueError):
                        continue
        return None


def resolve_request(library, raw):
    url = urlsplit(raw)
    if url.scheme or url.netloc or url.fragment:
        return None
    match = LEGACY.fullmatch(url.path)
    if match and not url.query:
        aid, size, fmt = match.groups()
        return library.find(int(aid), int(size), ("jpg" if fmt.lower() in ("jpg", "jpeg") else "png",))
    match = MODERN.fullmatch(url.path)
    if match:
        query = parse_qs(url.query, keep_blank_values=True)
        if set(query) != {"size"} or len(query["size"]) != 1 or not re.fullmatch(r"[0-9]{1,4}", query["size"][0]):
            return None
        return library.find(int(match.group(1)), int(query["size"][0]), ("jpg", "png"))
    return None


class NativePortraitEngine:
    """Persistent read-only Rust worker behind the existing exclusive socket."""
    MAX_INDEX = 32 * 1024 * 1024
    MAX_REPLY = MAX_BYTES + 1024

    def __init__(self, library, binary):
        self.library = library
        self.binary = Path(binary)
        self.process = None
        self.mode = "Native HTTP engine starting"

    def _read_exact(self, length):
        data = self.process.stdout.read(length)
        if len(data) != length:
            raise ValueError("Native portrait response pipe closed")
        return data

    def _exchange(self, payload, *, timeout=8):
        process = self.process
        if process is None or process.poll() is not None:
            raise ValueError("Native portrait worker unavailable")
        if not payload or len(payload) > self.MAX_INDEX:
            raise ValueError("Native portrait frame exceeds limit")
        # Watchdog may stop only the owned, read-only worker, never the game.
        def expired():
            try:
                process.kill()
            except OSError:
                pass
        watchdog = threading.Timer(timeout, expired)
        watchdog.daemon = True
        watchdog.start()
        try:
            process.stdin.write(len(payload).to_bytes(4, "little"))
            process.stdin.write(payload)
            process.stdin.flush()
            length = int.from_bytes(self._read_exact(4), "little")
            if not 1 <= length <= self.MAX_REPLY:
                raise ValueError("Native portrait reply exceeds limit")
            return self._read_exact(length)
        finally:
            watchdog.cancel()
            watchdog.join()

    def start(self):
        import subprocess
        try:
            if linked(self.binary) or not self.binary.is_file():
                raise ValueError("Native portrait executable unavailable")
            fields = bytearray(b"portrait-worker-1\0")
            for (aid, size, fmt), path in self.library.index.items():
                rel = str(path.relative_to(self.library.root))
                record = "\0".join((str(aid), str(size or 0), fmt, rel)).encode("utf-8") + b"\0"
                if len(fields) + len(record) > self.MAX_INDEX:
                    raise ValueError("Native portrait index exceeds limit")
                fields.extend(record)
            self.process = subprocess.Popen([str(self.binary), "portrait-worker", str(self.library.root)],
                                            cwd=ROOT, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                            stderr=subprocess.DEVNULL,
                                            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
            if self._exchange(fields, timeout=20) != b"READY portrait-worker-1":
                raise ValueError("Native portrait handshake refused")
            self.mode = "Native HTTP engine active"
        except (OSError, ValueError, subprocess.SubprocessError):
            self.fallback()

    def response(self, method, target):
        if self.mode != "Native HTTP engine active":
            return None
        try:
            if (method not in ("GET", "HEAD") or any(c.isspace() or ord(c) < 32 or ord(c) == 127 for c in target)
                    or len(target) > 4096):
                return None
            request = f"{method} {target} HTTP/1.1\r\n\r\n".encode("utf-8")
            response = self._exchange(request)
            if not response.startswith((b"HTTP/1.1 200 ", b"HTTP/1.1 404 ", b"HTTP/1.1 400 ",
                                        b"HTTP/1.1 431 ", b"HTTP/1.1 405 ")) or b"\r\n\r\n" not in response:
                raise ValueError("Invalid native HTTP response")
            return response
        except (OSError, ValueError):
            self.fallback()
            return None

    def fallback(self):
        self.close()
        self.mode = "Native HTTP engine unavailable; legacy fallback"

    def close(self):
        import subprocess
        process = self.process
        self.process = None
        if process is None:
            return
        try:
            process.stdin.close()
        except OSError:
            pass
        try:
            process.wait(timeout=2)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=3)
        finally:
            process.stdout.close()


def handler(library, engine=None):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass  # no request-level console spam
        def do_GET(self):
            self.answer(True)
        def do_HEAD(self):
            self.answer(False)
        def answer(self, body):
            if engine is not None:
                response = engine.response("GET" if body else "HEAD", self.path)
                if response is not None:
                    self.close_connection = True
                    try:
                        self.wfile.write(response)
                    except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError, TimeoutError):
                        pass
                    return
            result = resolve_request(library, self.path)
            if result is None:
                self.send_error(404)
                return
            fmt, data = result
            self.send_response(200)
            self.send_header("Content-Type", "image/jpeg" if fmt == "jpg" else "image/png")
            self.send_header("Content-Length", str(len(data)))
            self.send_header("Cache-Control", "private, max-age=3600")
            self.send_header("X-Content-Type-Options", "nosniff")
            self.end_headers()
            if body:
                try:
                    self.wfile.write(data)
                except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
                    pass
        def setup(self):
            super().setup()
            self.connection.settimeout(5)
    return Handler


class LocalHTTPServer(HTTPServer):
    """Exclusive loopback listener; do not share or take over another service."""
    allow_reuse_address = False

    def server_bind(self):
        if hasattr(socket, "SO_EXCLUSIVEADDRUSE"):
            self.socket.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
        super().server_bind()


class PortraitService:
    """Launcher-owned exclusive socket with optional read-only Rust engine."""
    def __init__(self, library, port=8091, *, native_binary=None):
        if not library.index:
            raise ValueError("No usable matched portraits")
        self.engine = NativePortraitEngine(library, native_binary) if native_binary is not None else None
        self.server = LocalHTTPServer(("127.0.0.1", port), handler(library, self.engine))
        self.server.timeout = 0.25
        self.port = self.server.server_port
        self.stopping = threading.Event()
        self.failure = None
        aid, size, fmt = next(iter(library.index))
        self.sample_url = f"http://127.0.0.1:{self.port}/Character/{aid}_{size or 128}.{fmt}"
        self.thread = threading.Thread(target=self._run, name="local-portraits", daemon=True)
        try:
            self.thread.start()
        except BaseException:
            self.server.server_close()
            raise

    @property
    def mode(self):
        return self.engine.mode if self.engine is not None else "Legacy HTTP engine"

    def _run(self):
        try:
            if self.engine is not None:
                self.engine.start()
            while not self.stopping.is_set():
                self.server.handle_request()
        except Exception as exc:
            self.failure = str(exc)
        finally:
            self.server.server_close()
            if self.engine is not None:
                try:
                    self.engine.close()
                except Exception as exc:
                    self.failure = "Portrait worker cleanup failed: " + str(exc)

    def stop(self):
        self.stopping.set()

    def alive(self):
        return self.thread.is_alive()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, required=True)
    parser.add_argument("--bundle", type=Path, default=ROOT / "out/content")
    parser.add_argument("--world", type=Path, help="Stopped world file; optionally include its owned player IDs")
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--check", action="store_true")
    mode.add_argument("--serve", action="store_true")
    parser.add_argument("--port", type=int, default=8091)
    args = parser.parse_args()
    try:
        if not 1024 <= args.port <= 65535:
            raise ValueError("Port must be 1024..65535")
        library = Library(args.root, agent_ids(args.bundle), player_ids(args.world))
        for key in sorted(library.stats):
            print(f"{key}: {library.stats[key]}", flush=True)
        if args.serve:
            if not library.index:
                raise ValueError("No usable matched portraits")
            with LocalHTTPServer(("127.0.0.1", args.port), handler(library)) as server:
                print(f"Read-only portrait service: http://127.0.0.1:{args.port}/ (Ctrl+C to stop)", flush=True)
                try:
                    server.serve_forever()
                except KeyboardInterrupt:
                    pass
        return 0
    except (OSError, ValueError) as exc:
        print("Portrait library refused:", exc)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
