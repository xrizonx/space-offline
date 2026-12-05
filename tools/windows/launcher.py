#!/usr/bin/env python3
"""Windows local-play launcher with explicit, backup-aware client setup actions."""
import importlib.util
import hashlib
import json
import os
from pathlib import Path
import queue
import re
import socket
import subprocess
import sys
import threading
import time
import uuid

ROOT = Path(__file__).resolve().parents[2]
BIN = ROOT / "out/windows-build/x86_64-pc-windows-msvc/release"
BUNDLE = ROOT / "out/content"
WORLD = ROOT / "var/windows/world.dat"
DEV_WORLD = ROOT / "var/windows/dev/world.dat"
SETTINGS = ROOT / "var/windows/launcher-settings.json"
PORTRAIT_SETTINGS = ROOT / "var/windows/portrait-settings.json"
PORTRAIT_PORT = 8091
ADMIN_PORT = 8090
HOST = "127.0.0.1"
PORT = 26000
LISTENER_CHECK_INTERVAL = 10.0
LISTENER_SNAPSHOT_MAX_AGE = 3.0

# -I removes the script directory from sys.path. Load this specific sibling.
_guard_spec = importlib.util.spec_from_file_location(
    "space_offline_isolation", Path(__file__).with_name("isolation.py"))
isolation = importlib.util.module_from_spec(_guard_spec)
_guard_spec.loader.exec_module(isolation)
_bundle_spec = importlib.util.spec_from_file_location(
    "space_offline_bundle_validation", Path(__file__).with_name("bundle_validation.py"))
bundle_validation = importlib.util.module_from_spec(_bundle_spec)
_bundle_spec.loader.exec_module(bundle_validation)
_listener_spec = importlib.util.spec_from_file_location(
    "space_offline_listener", Path(__file__).with_name("listener.py"))
listener = importlib.util.module_from_spec(_listener_spec)
_listener_spec.loader.exec_module(listener)
_portrait_spec = importlib.util.spec_from_file_location(
    "space_offline_portraits", Path(__file__).with_name("portrait_library.py"))
portraits = importlib.util.module_from_spec(_portrait_spec)
_portrait_spec.loader.exec_module(portraits)


def pinned_build(root=ROOT):
    rows = [line.split("\t") for line in
            (root / "tools/builds.tsv").read_text(encoding="utf-8").splitlines()
            if line and not line.startswith("#")]
    pins = [row[0] for row in rows if len(row) >= 3 and row[2] == "pinned"]
    if len(pins) != 1:
        raise ValueError("Expected exactly one pinned client build")
    return pins[0]


def login_token(user, password):
    if (not re.fullmatch(r"[A-Za-z0-9 _'-]{3,24}", user)
            or user != user.strip() or "  " in user):
        raise ValueError("Use a valid 3-24 character account name.")
    if (not 8 <= len(password) <= 256
            or any(c.isspace() or ord(c) < 32 or c == "=" for c in password)
            or password.casefold() in
            {user.casefold(), "offline", "dev", "token", "a-token", "probe-123"}):
        raise ValueError("Use a valid 8-256 character password without spaces or '='.")
    return user + ":" + password


def refuse_linked_path(path, *, single_link=False, allow_missing=False):
    """Reject reparse points before resolving a path (including junctions)."""
    path = Path(path).absolute()
    for entry in (*reversed(path.parents), path):
        try:
            info = entry.lstat()
        except FileNotFoundError:
            if allow_missing:
                continue
            raise
        if entry.is_symlink() or getattr(info, "st_file_attributes", 0) & 0x400:
            raise ValueError("Linked or redirected path refused: " + str(entry))
    if single_link and path.exists() and path.stat().st_nlink != 1:
        raise ValueError("Hard-linked writable client file refused: " + str(path))
    return path


def client_copy(path, root=ROOT):
    if not str(path).strip():
        raise ValueError("Select your separate tq-offline client folder.")
    client = refuse_linked_path(path).resolve(strict=True)
    if client.name.casefold() != "tq-offline":
        raise ValueError("Select a separate client folder named tq-offline, not the live install.")
    if client.is_relative_to(Path(root).resolve()) and Path(root).resolve() == ROOT:
        raise ValueError("Keep the separate client outside the project directory.")
    refuse_linked_path(client / "bin64/exefile.exe")
    if not (client / "bin64/exefile.exe").is_file():
        raise ValueError("Client executable missing.")
    if not (client.parent / "ResFiles").is_dir():
        raise ValueError("Complete sibling ResFiles directory required.")
    refuse_linked_path(client.parent / "ResFiles")
    refuse_linked_path(client / "start.ini")
    ini = (client / "start.ini").read_text(encoding="utf-8-sig")
    builds = re.findall(r"(?im)^\s*build\s*=\s*(\d+)\s*$", ini)
    if builds != [pinned_build(root)]:
        raise ValueError("Unsupported client build: expected " + pinned_build(root)
                         + ", found " + (", ".join(builds) or "none") + ". Do not edit start.ini to change the build.")
    return client


def load_settings(file=SETTINGS):
    try:
        data = json.loads(file.read_text(encoding="utf-8"))
        if isinstance(data, dict) and data.get("schema") == 1:
            value = data.get("client_folder")
            if isinstance(value, str) and len(value) <= 4096:
                return value
    except (OSError, ValueError):
        pass
    return ""


def save_settings(client_folder, file=SETTINGS):
    # An explicit save action, only a local folder preference. Never passwords,
    # account names, network confirmation, command arguments or control tokens.
    if not isinstance(client_folder, str) or len(client_folder) > 4096:
        raise ValueError("Invalid folder preference")
    file.parent.mkdir(parents=True, exist_ok=True)
    tmp = file.with_name(file.name + "." + uuid.uuid4().hex + ".tmp")
    try:
        tmp.write_text(json.dumps({"schema": 1, "client_folder": client_folder},
                                  ensure_ascii=False) + "\n", encoding="utf-8")
        tmp.replace(file)
    finally:
        tmp.unlink(missing_ok=True)


def load_portrait_settings(file=PORTRAIT_SETTINGS):
    try:
        data = json.loads(file.read_text(encoding="utf-8"))
        if isinstance(data, dict) and data.get("schema") == 1:
            folder, enabled = data.get("folder"), data.get("enabled")
            if isinstance(folder, str) and len(folder) <= 4096 and type(enabled) is bool:
                return folder, enabled and bool(folder.strip())
    except (OSError, ValueError):
        pass
    return "", False


def save_portrait_settings(folder, enabled, file=PORTRAIT_SETTINGS):
    if not isinstance(folder, str) or len(folder) > 4096 or type(enabled) is not bool:
        raise ValueError("Invalid portrait preferences")
    if enabled and not folder.strip():
        raise ValueError("Select a portrait folder before enabling the service.")
    file.parent.mkdir(parents=True, exist_ok=True)
    tmp = file.with_name(file.name + "." + uuid.uuid4().hex + ".tmp")
    try:
        tmp.write_text(json.dumps({"schema": 1, "folder": folder, "enabled": enabled},
                                  ensure_ascii=False) + "\n", encoding="utf-8")
        tmp.replace(file)
    finally:
        tmp.unlink(missing_ok=True)


def native_command(command, *args, binary=None, timeout=20):
    binary = BIN / "eve-launcher.exe" if binary is None else Path(binary)
    refuse_linked_path(binary)
    return subprocess.run([str(binary), command, *map(str, args)], cwd=ROOT,
                          capture_output=True, timeout=timeout, check=True,
                          creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))


def native_preferences_read(category, *, root=ROOT, binary=None):
    data = native_command("prefs-read", root, category, binary=binary).stdout
    if len(data) > 65536:
        raise ValueError("Oversized native preferences")
    doc = json.loads(data.decode("utf-8"))
    expected = {"schema", "folder", "enabled"} if category == "portrait" else {"schema", "client_folder"}
    field = "folder" if category == "portrait" else "client_folder"
    if (not isinstance(doc, dict) or set(doc) != expected or doc["schema"] != 1
            or not isinstance(doc[field], str) or len(doc[field]) > 4096
            or (category == "portrait" and type(doc["enabled"]) is not bool)):
        raise ValueError("Invalid native preferences")
    return (doc[field], doc["enabled"]) if category == "portrait" else doc[field]


def native_preferences_write(category, folder, enabled=False, *, root=ROOT, binary=None):
    native_command("prefs-write", root, category, folder, int(enabled), binary=binary)


def selected_preference(category, native):
    if native:
        try:
            return native_preferences_read(category)
        except (OSError, ValueError, subprocess.SubprocessError):
            pass  # legacy settings remain the compatibility fallback
    return load_portrait_settings() if category == "portrait" else load_settings()


def remember_preference(category, folder, enabled=False, *, native=False):
    if native:
        try:
            native_preferences_write(category, folder, enabled)
        except (OSError, ValueError, subprocess.SubprocessError) as exc:
            raise ValueError("Native preference write refused; disable the Rust controls option to use legacy settings.") from exc
    elif category == "portrait":
        save_portrait_settings(folder, enabled)
    else:
        save_settings(folder)


def listener_owned(port, pid, *, native=False):
    if not native:
        return listener.owned(port, pid)
    if type(pid) is not int or pid <= 0:
        return False
    try:
        native_command("listener-owned", port, pid, timeout=12)
        return True
    except (OSError, ValueError, subprocess.SubprocessError):
        return False  # never bypass an ownership failure


def portrait_summary(library):
    counts = library.stats
    return (f"{counts['agents']:,} agents matched | {counts['images']:,} images | "
            f"{counts['missing_agents']:,} NPC missing | {counts['players']:,} players matched | "
            f"{counts['missing_players']:,} player images missing | {counts['duplicate']:,} duplicate entries | "
            f"{counts['invalid']:,} invalid | {counts['unknown_id']:,} unmatched files")


def native_portrait_library(folder, bundle, world, *, binary=None):
    """Use the native read-only index, retaining the existing validated HTTP reader."""
    import collections
    root = portraits.safe_root(folder)
    binary = BIN / "eve-launcher.exe" if binary is None else Path(binary)
    refuse_linked_path(binary)
    # These files are read-only; the established preflight/selected-world
    # checks still run in Python. Never use a server-supplied path.
    result = subprocess.run([str(binary), "portrait-index", str(root), str(bundle), str(world)],
                            cwd=ROOT, capture_output=True, check=True, timeout=180,
                            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    data = result.stdout
    if not data.endswith(b"\0") or len(data) > 32 * 1024 * 1024:
        raise ValueError("Malformed native portrait index")
    fields = iter(data[:-1].decode("utf-8", errors="strict").split("\0"))
    if next(fields, None) != "portrait-index-1":
        raise ValueError("Unknown portrait index protocol")
    library = portraits.Library.__new__(portraits.Library)
    library.root = root
    library.index = {}
    library.duplicates = set()
    library.stats = collections.Counter()
    allowed = {"images", "agents", "players", "missing_agents", "missing_players",
               "duplicate", "invalid", "unknown_id", "unsupported_size"}
    npc = portraits.agent_ids(bundle)
    pilots = portraits.player_ids(world) - npc
    for kind in fields:
        if kind == "stat":
            name, value = next(fields, ""), next(fields, "")
            if name not in allowed or name in library.stats or not re.fullmatch(r"[0-9]{1,7}", value):
                raise ValueError("Invalid portrait count")
            library.stats[name] = int(value)
        elif kind == "image":
            raw_id, raw_size, fmt, rel = (next(fields, "") for _ in range(4))
            if not re.fullmatch(r"[1-9][0-9]{0,18}", raw_id) or not re.fullmatch(r"[0-9]{1,4}", raw_size):
                raise ValueError("Invalid native image key")
            aid, size = int(raw_id), int(raw_size)
            relative = Path(rel)
            if (aid not in npc and aid not in pilots or size not in portraits.SIZES | {0}
                    or fmt not in {"jpg", "png"} or not rel or relative.anchor
                    or ".." in relative.parts):
                raise ValueError("Invalid native image entry")
            key = (aid, size or None, fmt)
            if key in library.index:
                raise ValueError("Duplicate native image key")
            library.index[key] = root / relative
        else:
            raise ValueError("Unknown native portrait index record")
    matched = {key[0] for key in library.index}
    expected = {"images": len(library.index), "agents": len(matched & npc),
                "players": len(matched & pilots), "missing_agents": len(npc - matched),
                "missing_players": len(pilots - matched)}
    if set(library.stats) != allowed or any(library.stats[k] != v for k, v in expected.items()):
        raise ValueError("Native portrait coverage mismatch")
    return library


def prepare_portraits(folder, enabled, bundle=BUNDLE, world=WORLD, *, native=False):
    """Optional feature: failure must not prevent normal game startup."""
    if not enabled:
        return None, "Portrait service disabled."
    try:
        if not folder.strip():
            raise ValueError("Choose an existing portrait folder.")
        warning = ""
        if native:
            try:
                library = native_portrait_library(folder, bundle, world)
                warning = "Native index | "
            except (OSError, ValueError, subprocess.SubprocessError):
                library = portraits.Library(folder, portraits.agent_ids(bundle), portraits.player_ids(world))
                warning = "Native index unavailable; legacy fallback | "
        else:
            library = portraits.Library(folder, portraits.agent_ids(bundle), portraits.player_ids(world))
        report = warning + portrait_summary(library)
        if not library.index:
            return None, "No usable matched portraits. " + report
        return library, report
    except (OSError, ValueError) as exc:
        return None, "Portraits unavailable: " + str(exc)


def control_directory(root=ROOT, parent=None, dev=True):
    local = Path(parent or os.environ.get("SPACE_OFFLINE_CONTROL_ROOT") or os.environ.get("LOCALAPPDATA", ""))
    if not local.is_absolute():
        raise ValueError("LocalApplicationData directory unavailable.")
    identity = hashlib.sha256(str(root.resolve()).casefold().encode("utf-8")).hexdigest()[:16]
    return local / ("SpaceOffline-Control-" + ("dev-" if dev else "prod-") + identity)


def prepare_control_directory(root=ROOT, dev=True, *, diagnostic_id=None, native=False):
    """Choose only a profile directory accepted by the same server ACL helper.
    No permissions on the profile or existing directories are changed.
    """
    import base64
    if diagnostic_id is not None and not re.fullmatch(r"[0-9a-f]{32}", diagnostic_id):
        raise ValueError("Invalid diagnostic session identifier.")
    override = os.environ.get("SPACE_OFFLINE_CONTROL_ROOT")
    roots = [override] if override else [os.environ.get("LOCALAPPDATA"), os.environ.get("USERPROFILE")]
    system = Path(os.environ.get("SystemRoot", ""))
    if not system.is_absolute():
        raise ValueError("Windows SystemRoot unavailable.")
    shell = system / "System32/WindowsPowerShell/v1.0/powershell.exe"
    script = (root / "server/crates/eve-server/src/private_acl.ps1").read_text(encoding="utf-8")
    encoded = base64.b64encode(script.encode("utf-16-le")).decode("ascii")
    reasons = {10: "invalid profile or directory path", 11: "not fixed NTFS",
               12: "parent ACL unreadable", 13: "directory creation failed",
               14: "directory not private", 16: "parent owner unexpected",
               17: "parent descriptor invalid", 18: "unsupported parent ACL",
               19: "parent permits destructive access", 21: "missing ancestor",
               22: "reparse ancestor", 23: "control directory is a repository or marker inspection failed",
               24: "private Git ignore guard missing, unsafe or invalid"}
    errors = []
    seen = set()
    for parent in roots:
        if not parent or not Path(parent).is_absolute() or parent.casefold() in seen:
            continue
        seen.add(parent.casefold())
        candidate = control_directory(root, parent, dev)
        if diagnostic_id is not None:
            candidate = candidate.with_name("SpaceOffline-Control-diag-" + diagnostic_id)
            if candidate.exists() or candidate.is_symlink():
                raise ValueError("Diagnostic session directory already exists.")
            # The client parses /fileLogDirectory using split('=') in upstream.
            if "=" in str(candidate):
                raise ValueError("Diagnostic path contains an unsupported equals sign.")
        if native:
            try:
                native_command("prepare-private", candidate, timeout=20)
                return candidate
            except (OSError, ValueError, subprocess.SubprocessError):
                errors.append(f"{parent}: native private ACL check refused")
                continue
        env = os.environ.copy()
        env.update(EVE_PRIVATE_ACL_OPERATION="prepare", EVE_PRIVATE_ACL_PATH=str(candidate))
        try:
            result = subprocess.run([str(shell), "-NoLogo", "-NoProfile", "-NonInteractive",
                                     "-EncodedCommand", encoded], env=env,
                                    stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                    stderr=subprocess.DEVNULL, timeout=15,
                                    creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        except (OSError, subprocess.TimeoutExpired):
            errors.append(f"{parent}: ACL helper unavailable or timed out")
            continue
        if result.returncode == 0:
            return candidate
        errors.append(f"{parent}: {reasons.get(result.returncode, 'ACL helper failed')} (code {result.returncode})")
    raise ValueError("No verified private server control directory. " + "; ".join(errors)
                     + ". Normal world remains available. Do not change profile ACLs or delete saves.")


def prepare_diagnostic_directory(*, native=False):
    """Opt-in private, fresh directory; never store captures with control tokens."""
    directory = prepare_control_directory(diagnostic_id=uuid.uuid4().hex, **({"native": True} if native else {}))
    refuse_linked_path(directory)
    (directory / "capture").mkdir(exist_ok=False)
    (directory / "client").mkdir(exist_ok=False)
    return directory


def server_args(stopfile, signup, dev=False, control=None, diagnostics=None):
    if dev and control is None:
        raise ValueError("Experimental controls require a private directory and separate dev world.")
    world = DEV_WORLD if dev else WORLD
    args = [str(BIN / "eve-offline-server.exe"),
            "--world", str(world), "--content", str(BUNDLE),
            "--authored", str(ROOT / "content"), "--world-accounts", "--chat",
            "--gateway", "--gateway-addr", HOST,
            "--bind", f"{HOST}:{PORT},signup={'on' if signup else 'off'}",
            "--stop-file", str(stopfile), "--status", str(world.parent / "status.tsv")]
    if dev:
        args.append("--dev")
    elif signup:
        args.append("--first-local-admin")
    if control is not None:
        args += ["--bot-control", str(control), "--admin", f"{HOST}:{ADMIN_PORT}"]
    if diagnostics is not None:
        args += ["--capture", str(diagnostics / "capture")]
    return args


def native_core_plan(command, fields, reference, *, binary=None):
    """One-shot native planner; reject divergence before starting a process."""
    binary = BIN / "eve-launcher.exe" if binary is None else Path(binary)
    try:
        refuse_linked_path(binary)
        if not binary.is_file():
            raise ValueError("Native launcher core missing; use the legacy planner if needed.")
        result = subprocess.run([str(binary), command, *map(str, fields)], cwd=ROOT,
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                timeout=10, check=True,
                                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        data = result.stdout
        if not data or len(data) > 128 * 1024 or not data.endswith(b"\0"):
            raise ValueError("Malformed native launcher plan.")
        plan = data[:-1].decode("utf-8", errors="strict").split("\0")
        if any(not item for item in plan) or plan != reference:
            raise ValueError("Native launcher plan differs from the legacy policy; no process started.")
        return plan
    except (OSError, UnicodeError, subprocess.SubprocessError) as exc:
        raise ValueError("Native launcher core failed; no process started. Uncheck the native core to use the legacy planner.") from exc


class NativeChild:
    """Popen-compatible view of the native supervisor's actual owned child.

    The reader consumes the single PID handshake off the GUI thread. Until it
    arrives, the listener probe is gated. The control pipe remains open for
    the whole session; closing it requests the child's normal stop marker.
    """
    def __init__(self, command, *, binary=None, initial_frame=None):
        binary = BIN / "eve-launcher.exe" if binary is None else Path(binary)
        refuse_linked_path(binary)
        self.process = subprocess.Popen([str(binary), *map(str, command)], cwd=ROOT,
                                        stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=subprocess.PIPE,
                                        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        self.pid = None
        self.started_at = time.monotonic()
        self.error_tail = b""
        self.error_reader = threading.Thread(target=self._read_errors, name="native-child-errors", daemon=True)
        self.error_reader.start()
        self.handshake_error = False
        self.reader = threading.Thread(target=self._read_pid, name="native-child-pid", daemon=True)
        self.reader.start()
        if initial_frame is not None:
            try:
                self.process.stdin.write(initial_frame)
                self.process.stdin.flush()
            except (OSError, ValueError):
                self.handshake_error = True
                self.request_stop()

    def _read_errors(self):
        try:
            while chunk := self.process.stderr.read1(4096):
                self.error_tail = (self.error_tail + chunk)[-4096:]
        except (OSError, ValueError):
            pass
        finally:
            self.process.stderr.close()

    def _read_pid(self):
        try:
            line = self.process.stdout.readline(80)
            match = re.fullmatch(rb"PID ([1-9][0-9]{0,9})\r?\n", line)
            if match and int(match.group(1)) <= 0xffffffff:
                self.pid = int(match.group(1))
            else:
                self.handshake_error = True
                self.request_stop()
        except (OSError, ValueError):
            self.handshake_error = True
            self.request_stop()
        finally:
            self.process.stdout.close()

    def request_stop(self):
        # Idempotent, no signal or force termination; EOF is the protocol.
        try:
            self.process.stdin.close()
        except (OSError, ValueError):
            pass

    def terminate(self):
        # For the native client only, pipe close invokes its owned-child safety stop.
        # Server and bot supervisors still implement cooperative stop-file behavior.
        self.request_stop()

    def poll(self):
        result = self.process.poll()
        if result is None and self.pid is None and time.monotonic() - self.started_at > 15:
            self.handshake_error = True
            self.request_stop()
        if result is not None:
            self.request_stop()
        return result

    @property
    def returncode(self):
        return self.process.returncode


class SessionChild(NativeChild):
    """Compatible GUI view; the integrated Rust controller owns the handle."""
    def __init__(self, session, role):
        self.session = session
        self.role = role
        self.pid = None
        self.started_at = time.monotonic()
        self.handshake_error = False
        self.error_tail = b""
        self.code = None
        self.stop_sent = False
        self.stop_rejected = False
        self.unconfirmed = False

    def request_stop(self):
        if self.code is None and not self.stop_sent:
            self.stop_rejected = False
            self.stop_sent = True
            try:
                self.session.send("stop-" + self.role)
            except (OSError, ValueError):
                self.stop_sent = False
                self.stop_rejected = True
                raise

    def terminate(self):
        self.request_stop()

    def poll(self):
        if self.code is None and self.pid is None and time.monotonic() - self.started_at > 15:
            self.handshake_error = True
            try:
                self.request_stop()
            except OSError:
                pass
        return self.code

    @property
    def returncode(self):
        return self.code


class NativeSession:
    """Single controller for actual server, bot and client child handles.
    Event reader never touches Tk. No password in the controller argv or logs.
    """
    def __init__(self, command, *, binary=None):
        binary = BIN / "eve-launcher.exe" if binary is None else Path(binary)
        refuse_linked_path(binary)
        self.children = {}
        self.recovery_required = False
        self.lock = threading.Lock()
        self.process = subprocess.Popen([str(binary), *map(str, command)], cwd=ROOT,
                                        stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                        stderr=subprocess.DEVNULL,
                                        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        self.server = self.children["server"] = SessionChild(self, "server")
        self.reader = threading.Thread(target=self._read_events, name="native-session-events", daemon=True)
        self.reader.start()

    def _read_events(self):
        try:
            while line := self.process.stdout.readline(128):
                match = re.fullmatch(rb"(START|STOP|EXIT|FAIL|ERROR) (client|bot|server) (-?[0-9]{1,10})\r?\n", line)
                if not match:
                    break
                event, role = (match.group(i).decode("ascii") for i in (1, 2))
                value = int(match.group(3))
                with self.lock:
                    child = self.children.get(role)
                    if child is None:
                        continue
                    if event == "START" and 0 < value <= 0xffffffff:
                        child.pid = value
                    elif event in ("EXIT", "FAIL"):
                        if event == "FAIL":
                            child.error_tail = b"Integrated session refused child start."
                        child.code = value
                    elif event == "ERROR":
                        child.stop_sent = False
                        child.stop_rejected = True
                        child.error_tail = b"Integrated session stop refused; inspect process state."
                    elif event == "STOP":
                        child.stop_rejected = False
                        child.stop_sent = True
        except (OSError, ValueError):
            pass
        finally:
            self.close_input()
            self.process.stdout.close()
            with self.lock:
                for child in self.children.values():
                    if child.code is None:
                        child.error_tail = b"Integrated controller disconnected; child exit NOT confirmed. Check processes and logs."
                        child.handshake_error = True
                        child.unconfirmed = True
                        self.recovery_required = True
                        child.code = 2

    def close_input(self):
        try:
            self.process.stdin.close()
        except (OSError, ValueError):
            pass

    def send(self, *fields):
        if self.process.poll() is not None:
            raise OSError("Integrated session controller exited")
        values = tuple(map(str, fields))
        if any("\0" in value for value in values):
            raise ValueError("Invalid session field")
        payload = "\0".join(values).encode("utf-8")
        if not 1 <= len(payload) <= 32768:
            raise ValueError("Session command exceeds limit")
        try:
            self.process.stdin.write(len(payload).to_bytes(4, "little") + payload)
            self.process.stdin.flush()
        except (OSError, ValueError):
            raise OSError("Integrated session command pipe unavailable") from None

    def start_child(self, role, *fields):
        with self.lock:
            previous = self.children.get(role)
            if previous is not None and previous.code is None:
                raise ValueError("Integrated child is already active")
            child = self.children[role] = SessionChild(self, role)
        try:
            self.send("start-" + role, *fields)
        except (OSError, ValueError):
            child.unconfirmed = True
            self.recovery_required = True
            self.close_input()
            child.code = 2
            raise
        return child


NATIVE_CLIENT_FLAGS = ["/noCrashReportUpload", "/resfileserver=http://127.0.0.1:9/"]
NATIVE_CLIENT_ENV = {
    "HTTP_PROXY": "http://127.0.0.1:9",
    "HTTPS_PROXY": "http://127.0.0.1:9",
    "NO_PROXY": "127.0.0.1,localhost,127.0.0.1",
    "EVE_PUBLIC_GATEWAY_ADDRESS": "127.0.0.1:8443",
    "EVE_CLIENT_SENTRY_DSN": "http://0@127.0.0.1:9/0",
}


def start_native_client(client, block, credential, diagnostics=None, *, session=None):
    # Fail closed on any manifest change: the native compiled policy must
    # exactly match the independently verified pinned-client launch block.
    if (str(block["build"]) != "3720952" or block["server"] != HOST
            or block["args"] != NATIVE_CLIENT_FLAGS or block["env"] != NATIVE_CLIENT_ENV):
        raise ValueError("Native client policy differs from verified manifest; use legacy client launch.")
    data = credential.encode("utf-8")
    if not 1 <= len(data) <= 2048:
        raise ValueError("Client credential exceeds native pipe limit.")
    if session is not None:
        return session.start_child("client", client, credential)
    frame = len(data).to_bytes(4, "little") + data
    return NativeChild(("supervise-client", ROOT, client, diagnostics if diagnostics is not None else ""),
                       initial_frame=frame)


def start_owned_process(args, log, *, native_command=None):
    if native_command is not None:
        return NativeChild(native_command)
    with log.open("xb") as stream:
        return subprocess.Popen(args, cwd=ROOT, stdout=stream, stderr=subprocess.STDOUT,
                                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))


def cooperative_stop(child, marker, *, existing_ok=False):
    if isinstance(child, NativeChild):
        child.request_stop()
    else:
        marker.touch(exist_ok=existing_ok)


def planned_server_args(stopfile, signup, dev=False, control=None, diagnostics=None, *, native=False):
    reference = server_args(stopfile, signup, dev, control, diagnostics)
    if not native:
        return reference
    return native_core_plan("server-plan", (ROOT, stopfile, int(signup), int(dev),
                                           control if control is not None else "",
                                           diagnostics if diagnostics is not None else ""), reference)


def shutdown_reference(state):
    """The ordered shutdown contract, retained as a safe legacy fallback."""
    client, bots, bots_stopping, server, server_stopping, portraits = state
    if client:
        return "close-client"
    if bots:
        return "wait-bots" if bots_stopping else "stop-bots"
    if server:
        return "wait-server" if server_stopping else "stop-server"
    return "stop-portraits" if portraits else "done"


def shutdown_plan(state, *, native=False, binary=None):
    if len(state) != 6 or any(type(value) is not bool for value in state):
        raise ValueError("Invalid session state")
    expected = shutdown_reference(state)
    if native:
        result = native_command("shutdown-next", *(int(value) for value in state), binary=binary, timeout=3)
        if result.stdout.decode("ascii", errors="strict").strip() != expected:
            raise ValueError("Native session policy disagrees with legacy stop order")
    return expected


def can_stop_server(server, stopfile, stopping, busy, client, bot):
    # A failed or slow readiness probe must not trap a running server.
    # The stop marker is honored once initialization reaches its stop loop.
    return (server is not None and server.poll() is None and stopfile is not None
            and not stopping and not busy and client is None and bot is None)


def bot_args(control, stopfile, dev=True):
    args = [str(BIN / "eve-bots.exe"), "--connect", f"{HOST}:{PORT}",
            "--content", str(BUNDLE), "--control", str(control),
            "--stop-file", str(stopfile)]
    if not dev:
        args += ["--closed", "--login-rate", "1", "--max-online", "20"]
    return args


def planned_bot_args(control, stopfile, dev=True, *, native=False):
    reference = bot_args(control, stopfile, dev)
    if not native:
        return reference
    return native_core_plan("bot-plan", (ROOT, control, stopfile, int(dev)), reference)


def content_module():
    # Keep tools/dis.py behind the standard library.
    if str(ROOT / "tools") not in sys.path:
        sys.path.append(str(ROOT / "tools"))
    import content
    return content


def require_manifest(*, allow_preparing=False):
    pending = BUNDLE.parent / "content-preparation.pending"
    if not allow_preparing and pending.exists():
        raise ValueError("Content preparation was interrupted or failed. Run Prepare content again "
                         "or the full Verify action before starting the server. See logs/windows.")
    manifest = BUNDLE / "MANIFEST.tsv"
    if not manifest.is_file():
        raise ValueError("Content has not been prepared. Select your separate tq-offline client, "
                         "close all client/server processes, "
                         "and click Prepare content. The manifest is generated locally.")
    refuse_linked_path(manifest)
    return manifest


def content_prepare_command(selected, confirmed, *, native=False):
    """Build an operator-requested command, never patch or launch a client."""
    if not confirmed:
        raise ValueError("Close all client, helper and server processes before preparing content.")
    if not selected.strip():
        raise ValueError("Select your separate tq-offline client folder first.")
    client = client_copy(selected)
    command = [sys.executable, "-I", str(ROOT / "tools/windows/prepare_content.py"),
               "--client", str(client), "--confirm-closed"]
    if native:
        command.append("--native-bytecode")
    return command


def prepare_local_content(selected, confirmed, *, native=False):
    command = content_prepare_command(selected, confirmed, native=True) if native else content_prepare_command(selected, confirmed)
    if any(reachable(port) for port in (PORT, 5222, 8443, ADMIN_PORT)):
        raise ValueError("Stop all local server processes before preparing content.")
    logdir = ROOT / "logs/windows"
    logdir.mkdir(parents=True, exist_ok=True)
    logpath = logdir / ("content-" + uuid.uuid4().hex + ".log")
    with logpath.open("xb") as log:
        result = subprocess.run(command, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT,
                                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    if result.returncode:
        raise ValueError(f"Content preparation failed (exit {result.returncode}). "
                         f"See {logpath.relative_to(ROOT)} for the exact extractor error.")
    require_manifest()
    return logpath


def setup_command(selected, action, confirmed, write_confirmed=False, cache_confirmed=False, *, native=False):
    """Construct only the supported setup commands; no credentials or shell."""
    if action not in ("plan", "prepare", "verify", "restore"):
        raise ValueError("Unknown client setup action.")
    if not confirmed:
        raise ValueError("Close all client, helper and server processes first.")
    if action in ("prepare", "restore") and not write_confirmed:
        raise ValueError("Explicit client write permission is required.")
    client = client_copy(selected)
    cmd = [sys.executable, "-u", "-I", str(ROOT / "tools/windows/client_setup.py"),
           action, "--client", str(client), "--confirm-closed"]
    if write_confirmed and action in ("prepare", "restore"):
        cmd.append("--confirm-copy-write")
        if cache_confirmed:
            cmd.append("--confirm-cache-write")
    if native:
        cmd.append("--native-maintenance")
    return cmd


def run_setup_action(selected, action, logpath, write_confirmed=False, cache_confirmed=False, *, native=False):
    command = setup_command(selected, action, True, write_confirmed, cache_confirmed, native=True) if native else setup_command(selected, action, True, write_confirmed, cache_confirmed)
    logpath = Path(logpath)
    logpath.parent.mkdir(parents=True, exist_ok=True)
    with logpath.open("xb") as log:
        result = subprocess.run(command, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT,
                                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
    if result.returncode:
        raise ValueError(f"{action.capitalize()} failed (exit {result.returncode}). "
                         f"See setup log: {logpath}")
    return logpath


def tail_log(path, limit=12000):
    """Read a bounded log tail even for very large extraction/server logs."""
    with Path(path).open("rb") as stream:
        stream.seek(0, os.SEEK_END)
        size = stream.tell()
        stream.seek(max(0, size - limit))
        return stream.read(limit).decode("utf-8", errors="replace")


def server_preflight(selected, dev=False, *, native=False):
    """Validate the local server and selected client without modifying saves."""
    if not (BIN / "eve-offline-server.exe").is_file():
        raise ValueError("Native server executable missing; extract a complete Windows preview.")
    ports = (PORT, 5222, 8443, ADMIN_PORT) if dev else (PORT, 5222, 8443)
    if any(reachable(port) for port in ports):
        raise ValueError("A required local server port is occupied. Stop the existing server.")
    client = client_copy(selected)
    if native:
        verify_native_bundle(client=client)
    else:
        verify_bundle()
        verify_bundle_sources(client)
    return client


def verify_bundle_sources(client, *, allow_preparing=False):
    require_manifest(allow_preparing=allow_preparing)
    content = content_module()
    single, _ = content.read_manifest(str(BUNDLE))
    if single.get("client_build") != pinned_build() or single.get("extractor") != content.extractor_hash():
        raise ValueError("Bundle no longer matches the pinned extractor/build.")
    inputs, sources = content.read_records(str(BUNDLE))
    provenance = BUNDLE.parent / "pyc-source.sha256"
    if provenance.is_file():
        refuse_linked_path(provenance)
        archive = refuse_linked_path(client / "code.ccp")
        if bundle_validation.digest(archive, "sha256") != provenance.read_text(encoding="ascii").strip():
            raise ValueError("Local code.ccp changed since extraction; prepare content again.")
    elif any(name.startswith("pyc:") for name in sources):
        raise ValueError("Missing local bytecode provenance; prepare content again.")
    bundle_validation.verify_inputs(ROOT, inputs)
    bundle_validation.verify_sources(ROOT, client, sources)


def verify_native_bundle(*, root=ROOT, binary=None, client=None, full=True):
    """Native read-only content integrity and selected-client provenance."""
    if client is None and not full:
        raise ValueError("Selected client required for provenance verification.")
    command = "bundle-verify" if client is None else "bundle-verify-client" if full else "bundle-verify-sources"
    arguments = (root,) if client is None else (root, client)
    try:
        native_command(command, *arguments, binary=binary, timeout=180)
    except subprocess.CalledProcessError as exc:
        reason = (exc.stderr or b"").decode("utf-8", errors="replace").strip()
        raise ValueError("Native content verification refused: " + (reason[-500:] or "see content manifest")) from None
    except (OSError, subprocess.SubprocessError):
        raise ValueError("Native content verification unavailable or timed out; no server started.") from None


def verify_bundle(*, allow_preparing=False):
    require_manifest(allow_preparing=allow_preparing)
    content = content_module()
    single, files = content.read_manifest(str(BUNDLE))
    if (single.get("client_build") != pinned_build()
            or single.get("systems") != "all" or not files
            or single.get("extractor") != content.extractor_hash()):
        raise ValueError("Missing, partial or stale pinned content bundle; re-extract first.")
    core = {"universe/celestials.tsv", "belts/rocks.tsv", "planets/pi-statics.tsv",
            "types/typedata.tsv", "types/skills.tsv"}
    if not core.issubset({row[0] for row in files}):
        raise ValueError("The bundle is missing required core sections; run a full extraction.")
    bundle_validation.verify_paths(BUNDLE, files)
    inputs, _ = content.read_records(str(BUNDLE))
    bundle_validation.verify_inputs(ROOT, inputs)
    if content.check_manifest(str(BUNDLE)):
        raise ValueError("Content manifest verification failed; re-extract and run --check.")


def native_launch_block(data):
    if len(data) > 16384:
        raise ValueError("Oversized native launch contract.")
    block = json.loads(data.decode("utf-8"))
    if (not isinstance(block, dict) or set(block) != {"build", "server", "env", "args", "forbid_args"}
            or str(block["build"]) != pinned_build() or block["server"] != HOST
            or block["args"] != NATIVE_CLIENT_FLAGS or block["env"] != NATIVE_CLIENT_ENV
            or block["forbid_args"] != ["/refreshToken", "/enableTelemetry", "/py", "/tools", "/thinclient"]):
        raise ValueError("Unexpected native launch contract.")
    return block


def prepare_launch(path, *, native=False):
    client = client_copy(path)
    # Native normal play no longer invokes the Python patcher for launch
    # verification or launch-env. Preparation and restoration are unchanged.
    if native:
        try:
            result = native_command("client-launch-verify", ROOT, client, timeout=320)
        except subprocess.CalledProcessError as exc:
            reason = (exc.stderr or b"").decode("utf-8", errors="replace").strip()
            raise ValueError("Native client verification refused: " + (reason[-400:] or "check client preparation")) from None
        except (OSError, subprocess.SubprocessError):
            raise ValueError("Native client verification unavailable or timed out.") from None
        return client, native_launch_block(result.stdout)
    patcher = [sys.executable, "-I", str(ROOT / "tools/eve_patch.py")]
    flags = ["--client", str(client), "--server", HOST]
    verify = subprocess.run(patcher + ["verify"] + flags, cwd=ROOT,
                            capture_output=True, text=True, encoding="utf-8",
                            errors="replace", creationflags=subprocess.CREATE_NO_WINDOW)
    if verify.returncode:
        raise ValueError("Client verification failed. Run the documented verify command manually.")
    result = subprocess.run(patcher + ["launch-env"] + flags + ["--json"],
                            cwd=ROOT, capture_output=True, text=True, encoding="utf-8",
                            errors="replace", check=True,
                            creationflags=subprocess.CREATE_NO_WINDOW)
    block = json.loads(result.stdout)
    if str(block["build"]) != pinned_build() or block["server"] != HOST:
        raise ValueError("Unexpected client launch manifest.")
    return client, block


def verified_launch(path, server_pid=None, *, native=False):
    """Read-only client verification and local listener ownership checks."""
    client, block = prepare_launch(path, native=True) if native else prepare_launch(path)
    if native:
        verify_native_bundle(client=client, full=False)
    else:
        verify_bundle_sources(client)
    if server_pid is not None and not listener_owned(PORT, server_pid, native=native):
        raise ValueError("Game port no longer belongs to the launched server.")
    return client, block, time.monotonic()


def snapshot_fresh(checked, now=None):
    if now is None:
        now = time.monotonic()
    return 0 <= now - checked <= LISTENER_SNAPSHOT_MAX_AGE


def monitor_local_listener(server_pid, *, native=False):
    """Check only the owned local game listener, not host connectivity."""
    try:
        return listener_owned(PORT, server_pid, native=native)
    except Exception:
        return False


def client_args(client, block, token, diagnostics=None):
    # Only fixed manifest flags and the documented local server/login options.
    args = [str(client / "bin64/exefile.exe"), "/server:" + HOST,
            "/ssoToken=" + token, *block["args"]]
    if diagnostics is not None:
        logdir = diagnostics / "client"
        if "=" in str(logdir):
            raise ValueError("Diagnostic path contains an unsupported equals sign.")
        args.append("/fileLogDirectory=" + str(logdir))
    return args


def reachable(port=PORT):
    try:
        with socket.create_connection((HOST, port), timeout=0.15):
            return True
    except OSError:
        return False


def probe_server(server_pid, admin=False, *, native=False):
    """Require ownership before opening a protocol probe; retain a reason for UI."""
    if native:
        if type(server_pid) is not int or server_pid <= 0:
            return False, "Waiting for owned game listener (127.0.0.1:26000)."
        try:
            native_command("server-ready", ROOT, server_pid, int(admin), timeout=37)
            return True, "Owned loopback server returned the expected game protocol greeting."
        except subprocess.CalledProcessError as exc:
            reason = (exc.stderr or b"").decode("utf-8", errors="replace").strip()
            return False, reason[-300:] or "Native server readiness check refused."
        except (OSError, ValueError, subprocess.SubprocessError):
            return False, "Native server readiness check unavailable or timed out."
    try:
        if not listener_owned(PORT, server_pid, native=native):
            return False, "Waiting for owned game listener (127.0.0.1:26000)."
        if admin and not listener_owned(ADMIN_PORT, server_pid, native=native):
            return False, "Waiting for owned local dashboard listener."
        result = subprocess.run([str(BIN / "eve-offline-server.exe"),
                                 "--probe", f"{HOST}:{PORT}"], cwd=ROOT,
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                timeout=4, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        if result.returncode:
            return False, f"Game greeting probe failed (exit {result.returncode})."
        if not listener_owned(PORT, server_pid, native=native):
            return False, "Game listener ownership changed during the probe."
        return True, "Owned loopback server returned the expected game protocol greeting."
    except subprocess.TimeoutExpired:
        return False, "Game greeting probe timed out."
    except (OSError, RuntimeError) as exc:
        return False, f"Local readiness check failed: {exc}"


def diagnostics(selected):
    """Read-only readiness checks; no client is launched, no files modified."""
    checks = []
    def check(label, fn):
        try:
            fn()
            checks.append(f"PASS  {label}")
        except Exception as exc:
            checks.append(f"FAIL  {label}: {exc}")
    def require_binary(name):
        if not (BIN / name).is_file():
            raise ValueError("missing")
    check("Server binary", lambda: require_binary("eve-offline-server.exe"))
    check("Bot worker binary (optional)", lambda: require_binary("eve-bots.exe"))
    check("Pinned content manifest and core sections", verify_bundle)
    check("Separate pinned client folder", lambda: client_copy(selected))
    if selected:
        check("Client patch and launch manifest (read-only)", lambda: prepare_launch(selected))
        check("Content matches selected client", lambda: verify_bundle_sources(client_copy(selected)))
    for port in (PORT, 5222, 8443, ADMIN_PORT):
        checks.append(("BUSY  " if reachable(port) else "FREE  ") + f"Loopback TCP {port}")
    return "\n".join(checks)


# Shared dark palette for the transitional GUI. The runtime remains independent
# of widget rendering, so the eventual native view can use the same palette.
DARK = {
    "window": "#10151D", "surface": "#19222E", "input": "#111923",
    "line": "#344457", "text": "#E7EEF7", "muted": "#AAB9CC",
    "accent": "#69C8EC", "accent_text": "#0D202D", "hover": "#293B4E",
    "disabled": "#8290A3", "danger": "#F1A7A2",
}


def apply_dark_theme(window, ttk):
    c = DARK
    style = ttk.Style(window)
    style.theme_use("clam")
    window.configure(background=c["window"])
    window.option_add("*Font", ("Segoe UI", 10))
    style.configure(".", background=c["window"], foreground=c["text"],
                    fieldbackground=c["input"], bordercolor=c["line"],
                    lightcolor=c["line"], darkcolor=c["line"],
                    troughcolor=c["input"], selectbackground=c["hover"],
                    selectforeground=c["text"], font=("Segoe UI", 10))
    style.configure("TFrame", background=c["window"])
    style.configure("Panel.TFrame", background=c["surface"])
    style.configure("TLabel", background=c["window"], foreground=c["text"])
    style.configure("Muted.TLabel", foreground=c["muted"])
    style.configure("Hero.TLabel", font=("Segoe UI", 23, "bold"))
    style.configure("Section.TLabel", font=("Segoe UI", 13, "bold"))
    style.configure("Status.TLabel", background=c["surface"], padding=(12, 7),
                    font=("Segoe UI", 10, "bold"))
    style.configure("TButton", padding=(12, 7), background=c["surface"],
                    foreground=c["text"], relief="flat", borderwidth=1)
    style.map("TButton", background=[("disabled", c["window"]), ("pressed", c["hover"]), ("active", c["hover"])],
              foreground=[("disabled", c["disabled"])])
    style.configure("Primary.TButton", background=c["accent"], foreground=c["accent_text"],
                    font=("Segoe UI", 10, "bold"))
    style.map("Primary.TButton", background=[("disabled", c["surface"]), ("active", "#A2E0F5")],
              foreground=[("disabled", c["disabled"])])
    style.configure("Stop.TButton", foreground=c["danger"])
    style.configure("TCheckbutton", background=c["window"], foreground=c["text"],
                    padding=(1, 4), indicatorcolor=c["input"])
    style.map("TCheckbutton", background=[("active", c["window"])],
              foreground=[("disabled", c["disabled"])],
              indicatorcolor=[("selected", c["accent"]), ("disabled", c["surface"])])
    style.configure("TEntry", padding=7, fieldbackground=c["input"], foreground=c["text"],
                    insertcolor=c["text"])
    style.map("TEntry", fieldbackground=[("disabled", c["surface"])],
              foreground=[("disabled", c["disabled"])])
    style.configure("TNotebook", background=c["window"], borderwidth=0, tabmargins=(0, 0, 0, 0))
    style.configure("TNotebook.Tab", padding=(16, 9), background=c["surface"], foreground=c["muted"])
    style.map("TNotebook.Tab", background=[("selected", c["hover"]), ("active", c["hover"])],
              foreground=[("selected", c["text"])])
    style.configure("TLabelframe", background=c["window"], bordercolor=c["line"])
    style.configure("TLabelframe.Label", background=c["window"], foreground=c["accent"])
    style.configure("Horizontal.TProgressbar", background=c["accent"], troughcolor=c["input"],
                    bordercolor=c["input"], lightcolor=c["accent"], darkcolor=c["accent"])
    style.configure("Vertical.TScrollbar", background=c["surface"], troughcolor=c["input"],
                    arrowcolor=c["muted"])
    return style


def main(*, ui_smoke=False):
    if os.name != "nt":
        sys.exit("This launcher is for Windows 11.")
    import tkinter as tk
    from tkinter import filedialog, messagebox, ttk

    window = tk.Tk()
    window.title("Space Offline | Windows 11 Launcher")
    if ui_smoke:
        window.withdraw()
    apply_dark_theme(window, ttk)
    window.geometry("1120x850")
    window.minsize(960, 720)
    frame = ttk.Frame(window, padding=18)
    frame.pack(fill="both", expand=True)
    frame.columnconfigure(0, weight=1)
    native_available = (BIN / "eve-launcher.exe").is_file()
    # Keep the new trust-control path opt-in until Windows CI and gameplay acceptance.
    native_controls_enabled = tk.BooleanVar(value=False)
    active_native_controls = False
    path = tk.StringVar(value="" if ui_smoke else selected_preference("client", native_available))
    user = tk.StringVar()
    password = tk.StringVar()
    # Local-only listener: first-time players can create accounts without a restart.
    # The operator may explicitly disable registration; the setting is not stored.
    signup = tk.BooleanVar(value=True)
    dev = tk.BooleanVar(value=False)
    production_admin = tk.BooleanVar(value=False)
    agency_diagnostics = tk.BooleanVar(value=False)
    native_core_enabled = tk.BooleanVar(value=native_available)
    active_native_core = False
    native_supervisor_enabled = tk.BooleanVar(value=False)
    integrated_enabled = tk.BooleanVar(value=False)
    native_session = None
    recovery_required = False
    native_portraits_enabled = tk.BooleanVar(value=False)
    native_client_enabled = tk.BooleanVar(value=False)
    active_native_supervisor = False
    saved_portrait_folder, saved_portrait_enabled = ("", False) if ui_smoke else selected_preference("portrait", native_available)
    portrait_path = tk.StringVar(value=saved_portrait_folder)
    portrait_enabled = tk.BooleanVar(value=saved_portrait_enabled)
    portrait_status = tk.StringVar(value="Portraits: not checked; native client image binding is experimental.")
    portrait_service = None
    portrait_runtime_report = ""
    shown_portrait_mode = None
    diagnostic_dir = None
    status = tk.StringVar(value="First run: select your offline client, then choose Setup & start server.")
    state_text = tk.StringVar(value="Server: stopped | Client: closed")
    live_log = None
    server_log = None
    bot_log = None
    shown_log = ""
    shown_log_signature = None
    server = None
    client = None
    bot = None
    bot_stopfile = None
    bot_stopping = False
    control = None
    active_dev = False
    active_signup = False
    stopfile = None
    ready = False
    busy = False
    stopping = 0.0
    started = 0.0
    next_probe = 0.0
    next_listener_check = 0.0
    listener_fault = False
    shutdown_requested = False
    last_shutdown_state = None
    results = queue.Queue()

    header = ttk.Frame(frame)
    header.grid(sticky="ew", pady=(0, 12))
    header.columnconfigure(0, weight=1)
    ttk.Label(header, text="SPACE OFFLINE", style="Hero.TLabel").grid(row=0, column=0, sticky="w")
    ttk.Label(header, text="WINDOWS 11  /  RUST RUNTIME PREVIEW", style="Muted.TLabel").grid(row=1, column=0, sticky="w")
    ttk.Label(header, text="LOCAL PLAY  •  127.0.0.1:26000", style="Status.TLabel").grid(row=0, column=1, sticky="e")
    ttk.Label(frame, textvariable=state_text, style="Status.TLabel").grid(sticky="ew", pady=(0, 6))
    notebook = ttk.Notebook(frame)
    notebook.grid(sticky="ew", pady=(0, 10))
    pages = {}
    for title in ("Play & server", "Client setup", "Bots & admin", "Portraits", "Runtime & diagnostics"):
        page = ttk.Frame(notebook, padding=(14, 12))
        page.columnconfigure(0, weight=1)
        notebook.add(page, text=title)
        pages[title] = page
    play_page, setup_page, bots_page, portrait_page, runtime_page = pages.values()
    ttk.Label(play_page, text="Local session", style="Section.TLabel").grid(sticky="w")
    ttk.Label(play_page, text="Separate offline client directory").grid(sticky="w", pady=(8, 0))
    paths = ttk.Frame(play_page)
    paths.grid(sticky="ew")
    paths.columnconfigure(0, weight=1)
    path_entry = ttk.Entry(paths, textvariable=path)
    path_entry.grid(row=0, column=0, sticky="ew")
    def browse():
        selected = filedialog.askdirectory()
        if selected:
            path.set(selected)
    browse_button = ttk.Button(paths, text="Browse", command=browse)
    browse_button.grid(row=0, column=1, padx=(6, 0))
    def remember():
        try:
            remember_preference("client", path.get(), native=native_controls_enabled.get())
            status.set("Client folder preference saved; no credentials saved.")
        except (OSError, ValueError):
            messagebox.showerror("Settings", "Could not save folder preference.")
    remember_button = ttk.Button(paths, text="Remember folder", command=remember)
    remember_button.grid(row=0, column=2, padx=(6, 0))
    fields = ttk.Frame(play_page)
    fields.grid(sticky="ew", pady=8)
    fields.columnconfigure((0, 1), weight=1)
    ttk.Label(fields, text="Local account").grid(row=0, column=0, sticky="w")
    ttk.Label(fields, text="Password (not saved)").grid(row=0, column=1, sticky="w")
    ttk.Entry(fields, textvariable=user).grid(row=1, column=0, sticky="ew", padx=(0, 5))
    ttk.Entry(fields, textvariable=password, show="*").grid(row=1, column=1, sticky="ew")
    signup_check = ttk.Checkbutton(play_page, text="Allow new local accounts (required for first login; local only)", variable=signup)
    signup_check.grid(sticky="w")
    admin_check = ttk.Checkbutton(play_page, text="Production administration (normal world, no dev cheats)", variable=production_admin)
    admin_check.grid(sticky="w")
    dev_check = ttk.Checkbutton(play_page, text="Experimental dev world and dev bot controls (separate save)", variable=dev)
    dev_check.grid(sticky="w")
    ttk.Label(runtime_page, text="Runtime features", style="Section.TLabel").grid(sticky="w")
    ttk.Label(runtime_page, text="Experimental Rust options remain opt-in. Legacy fallbacks are retained.", style="Muted.TLabel").grid(sticky="w", pady=(0, 8))
    agency_check = ttk.Checkbutton(runtime_page, text="Agency diagnostics (private client logs and protocol captures; may contain sensitive data)", variable=agency_diagnostics)
    agency_check.grid(sticky="w")
    native_check = ttk.Checkbutton(runtime_page, text="Use native Rust launch core (preview; Python GUI retained)", variable=native_core_enabled)
    native_check.grid(sticky="w")
    native_supervisor_check = ttk.Checkbutton(runtime_page, text="Experimental Rust process supervisor (server and bots)", variable=native_supervisor_enabled)
    native_supervisor_check.grid(sticky="w")
    integrated_check = ttk.Checkbutton(runtime_page, text="Experimental integrated Rust session (server, bots and client)", variable=integrated_enabled)
    integrated_check.grid(sticky="w")
    native_portraits_check = ttk.Checkbutton(runtime_page, text="Experimental Rust portrait index & HTTP engine (exclusive local socket)", variable=native_portraits_enabled)
    native_portraits_check.grid(sticky="w")
    native_controls_check = ttk.Checkbutton(runtime_page, text="Experimental Rust settings and Windows verification", variable=native_controls_enabled)
    native_controls_check.grid(sticky="w")
    native_client_check = ttk.Checkbutton(runtime_page, text="Experimental Rust client supervisor (pinned offline client)", variable=native_client_enabled)
    native_client_check.grid(sticky="w")
    # CarbonIO is the network layer; do not disable it or invent a cosmetic flag.
    carbon_check = ttk.Checkbutton(runtime_page, text="Hide Carbon.io overlay (awaiting verified client setting)", state="disabled")
    carbon_check.grid(sticky="w")
    ttk.Label(portrait_page, text="Local image library", style="Section.TLabel").grid(sticky="w")
    portrait_panel = ttk.LabelFrame(portrait_page, text="Agent and player portraits", padding=12)
    portrait_panel.grid(sticky="ew", pady=(6, 0))
    portrait_panel.columnconfigure(0, weight=1)
    portrait_check = ttk.Checkbutton(portrait_panel, text="Start portrait service with game server (127.0.0.1:8091)", variable=portrait_enabled)
    portrait_check.grid(row=0, column=0, columnspan=4, sticky="w")
    portrait_entry = ttk.Entry(portrait_panel, textvariable=portrait_path)
    portrait_entry.grid(row=1, column=0, sticky="ew")
    def browse_portraits():
        selected = filedialog.askdirectory(title="Select your existing agent portrait collection")
        if selected:
            portrait_path.set(selected)
            portrait_status.set("Portrait folder selected. Check coverage or start the server.")
    portrait_browse = ttk.Button(portrait_panel, text="Browse", command=browse_portraits)
    portrait_browse.grid(row=1, column=1, padx=(6, 0))
    def remember_portraits():
        try:
            remember_preference("portrait", portrait_path.get(), portrait_enabled.get(), native=native_controls_enabled.get())
            portrait_status.set("Portrait preferences saved. Images are not copied.")
        except (OSError, ValueError) as exc:
            messagebox.showerror("Portrait preferences", str(exc))
    portrait_remember = ttk.Button(portrait_panel, text="Remember", command=remember_portraits)
    portrait_remember.grid(row=1, column=2, padx=(6, 0))
    ttk.Label(portrait_panel, textvariable=portrait_status, wraplength=850).grid(row=2, column=0, columnspan=4, sticky="w", pady=(4, 0))
    ttk.Label(play_page, text="Use separate client files and local-only credentials. Network adapters may remain connected; "
                         "the local listener check is not a network jail.",
              wraplength=850, style="Muted.TLabel").grid(sticky="w", pady=(6, 0))
    buttons = ttk.Frame(play_page)
    buttons.grid(sticky="ew", pady=12)

    def work(fn, done):
        nonlocal busy
        busy = True
        def worker():
            try:
                results.put((done, fn(), None))
            except Exception as exc:
                results.put((done, None, str(exc)))
        threading.Thread(target=worker, daemon=True).start()

    def check_portraits():
        if busy or server is not None or portrait_service is not None:
            return
        folder = portrait_path.get()
        portrait_status.set("Checking portrait coverage against installed agents...")
        def checked(result):
            _, report = result
            portrait_status.set(report)
        selected_world = DEV_WORLD if dev.get() else WORLD
        use_native = native_portraits_enabled.get()
        work(lambda: prepare_portraits(folder, True, world=selected_world, native=use_native), checked)

    portrait_scan = ttk.Button(portrait_panel, text="Check coverage", command=check_portraits)
    portrait_scan.grid(row=1, column=3, padx=(6, 0))

    def preview_portrait():
        if portrait_service is not None and portrait_service.alive() and not portrait_service.stopping.is_set():
            import webbrowser
            webbrowser.open(portrait_service.sample_url)

    portrait_preview = ttk.Button(portrait_panel, text="Preview matched image", command=preview_portrait, state="disabled")
    portrait_preview.grid(row=3, column=0, sticky="w", pady=(4, 0))
    ttk.Label(portrait_panel, text="NPC rendering confirmed; local HTTP routing and player rendering require verification.").grid(row=3, column=1, columnspan=3, sticky="w")

    def inspect_client_contracts():
        if busy or server is not None or client is not None or bot is not None:
            return
        selected = path.get()
        status.set("Inspecting pinned local client portrait and cosmetic symbols (read-only)...")
        def inspect_worker():
            clientdir = client_copy(selected)
            archive = refuse_linked_path(clientdir / "code.ccp")
            result = subprocess.run([sys.executable, "-I", str(ROOT / "tools/windows/client_contracts.py"), str(archive)],
                                    cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace",
                                    timeout=180, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
            if result.returncode:
                raise ValueError("Local contract inspection failed: " + result.stderr[-500:])
            directory = ROOT / "logs/windows"
            directory.mkdir(parents=True, exist_ok=True)
            report = directory / ("client-contracts-" + uuid.uuid4().hex + ".txt")
            with report.open("x", encoding="utf-8") as output:
                output.write(result.stdout)
            return report
        def inspected(report):
            status.set("Client contract report saved: " + report.name)
            messagebox.showinfo("Client contract inspection", "Read-only report saved:\n" + str(report) + "\nReview before sharing. No client files changed.")
        work(inspect_worker, inspected)

    contract_button = ttk.Button(portrait_panel, text="Inspect client contracts", command=inspect_client_contracts)
    contract_button.grid(row=4, column=0, sticky="w", pady=(4, 0))

    def start_done(options):
        nonlocal server, stopfile, ready, started, stopping, next_probe, active_dev, active_signup, control, live_log, server_log, listener_fault
        nonlocal diagnostic_dir, portrait_service, active_native_core, active_native_supervisor, active_native_controls
        nonlocal portrait_runtime_report, shown_portrait_mode, native_session
        requested_dev, requested_signup, selected_control, selected_diagnostics, portrait_result = options
        ports = (PORT, 5222, 8443, ADMIN_PORT) if selected_control is not None else (PORT, 5222, 8443)
        if any(reachable(port) for port in ports):
            raise ValueError("A required local game, chat, gateway or dashboard port is occupied.")
        world = DEV_WORLD if requested_dev else WORLD
        world.parent.mkdir(parents=True, exist_ok=True)
        logdir = ROOT / "logs/windows"
        logdir.mkdir(parents=True, exist_ok=True)
        runid = uuid.uuid4().hex
        stopfile = world.parent / ("launcher-" + runid + ".stop")
        live_log = server_log = logdir / ("server-" + runid + ".log")
        diagnostic_dir = selected_diagnostics
        selected_integrated = integrated_enabled.get()
        selected_supervisor = native_supervisor_enabled.get() or selected_integrated
        selected_native = native_core_enabled.get() or selected_supervisor
        args = planned_server_args(stopfile, requested_signup, requested_dev, selected_control, diagnostic_dir, native=selected_native)
        command = None
        if selected_supervisor:
            command = ("supervise-server", ROOT, stopfile, int(requested_signup), int(requested_dev),
                       selected_control if selected_control is not None else "",
                       diagnostic_dir if diagnostic_dir is not None else "", live_log)
        if selected_integrated:
            native_session = NativeSession(("session-supervisor", *command[1:]))
            server = native_session.server
        else:
            native_session = None
            server = start_owned_process(args, live_log, native_command=command)
        active_dev, active_signup, control = requested_dev, requested_signup, selected_control
        active_native_core = selected_native
        active_native_supervisor = selected_supervisor
        active_native_controls = native_controls_enabled.get()
        library, report = portrait_result
        portrait_status.set(report)
        if library is not None:
            try:
                binary = BIN / "eve-launcher.exe" if native_portraits_enabled.get() else None
                portrait_service = portraits.PortraitService(library, PORTRAIT_PORT, native_binary=binary)
                portrait_runtime_report = report
                shown_portrait_mode = None
                portrait_status.set("Starting local portrait service | " + report)
            except (OSError, ValueError, RuntimeError) as exc:
                portrait_status.set("Portrait service not started: " + str(exc) + " (game server unaffected)")
        listener_fault = False
        ready = False
        stopping = 0.0
        started = time.monotonic()
        next_probe = started
        status.set("Server starting; waiting for game protocol greeting...")

    def guided_setup(action="prepare", start_after=False):
        nonlocal live_log
        if recovery_required or native_session is not None or shutdown_requested or busy or server is not None or client is not None or bot is not None or portrait_service is not None:
            return
        selected = path.get()
        try:
            selected = str(client_copy(selected))
        except (OSError, ValueError) as exc:
            messagebox.showerror("Client folder", str(exc))
            return
        if start_after and not (BIN / "eve-offline-server.exe").is_file():
            messagebox.showerror("Server package", "Extract a complete native Windows preview first.")
            return
        if not messagebox.askyesno("Client setup",
                "Confirm all other game clients, helpers and servers are closed. Continue?"):
            return
        writes = action in ("prepare", "restore")
        if writes and not messagebox.askyesno("Client copy permission",
                f"{action.capitalize()} only this separate client copy?\n\n{selected}\n\n"
                "Existing saves and original client backups will be retained."):
            return
        cache_ok = False
        if writes:
            cache_ok = messagebox.askyesno("Shared resource cache",
                "Allow configuring/restoring the current Windows user's EVE CACHEFOLDER? "
                "Other EVE installations for this user share the setting. "
                "The previous value is backed up. No network settings change.")
        options = (dev.get(), signup.get())
        use_admin = options[0] or production_admin.get()
        capture_requested = agency_diagnostics.get() and start_after
        portrait_options = (portrait_path.get(), portrait_enabled.get() and start_after)
        use_native_portraits = native_portraits_enabled.get()
        use_native_controls = native_controls_enabled.get()
        live_log = ROOT / "logs/windows" / ("setup-" + uuid.uuid4().hex + ".log")
        selected_log = live_log
        status.set(f"{action.capitalize()} running; progress is shown below.")
        def setup_worker():
            result = run_setup_action(selected, action, selected_log, writes, cache_ok, native=use_native_controls)
            control_path = None
            if start_after:
                server_preflight(selected, use_admin, native=use_native_controls)
                if use_admin:
                    control_path = prepare_control_directory(dev=options[0], native=use_native_controls)
            diag_path = prepare_diagnostic_directory(native=use_native_controls) if capture_requested else None
            return result, control_path, diag_path, prepare_portraits(*portrait_options, world=DEV_WORLD if options[0] else WORLD, native=use_native_portraits)
        def finished(result):
            logpath, control_path, diag_path, portrait_result = result
            if action in ("prepare", "verify"):
                try:
                    remember_preference("client", selected, native=use_native_controls)
                except (OSError, ValueError):
                    messagebox.showwarning("Settings", "Setup passed, but the folder preference could not be saved.")
            if start_after:
                start_done((*options, control_path, diag_path, portrait_result))
            else:
                status.set(f"{action.capitalize()} completed. Log: {logpath.name}")
                messagebox.showinfo("Client setup", f"{action.capitalize()} completed.\nLog: {logpath}")
        work(setup_worker, finished)

    def prepare_content():
        if recovery_required or shutdown_requested or native_session is not None or busy or server is not None or bot is not None or client is not None or portrait_service is not None:
            return
        selected = path.get()
        if not selected.strip():
            messagebox.showerror("Client required", "Select your separate tq-offline client first.")
            return
        if not messagebox.askyesno("Prepare local content",
                "Confirm every client, helper and server is closed. Extract and verify a full bundle "
                "from your own pinned offline copy? Existing saves will not be changed."):
            return
        def prepared(logpath):
            status.set("Content prepared and verified. Start server when ready.")
            messagebox.showinfo("Content ready", "The local bundle passed verification.\nLog: " + str(logpath.relative_to(ROOT)))
        status.set("Extracting and verifying local content; see logs/windows.")
        use_native = native_controls_enabled.get()
        work(lambda: prepare_local_content(selected, True, native=use_native), prepared)

    def start():
        if recovery_required or native_session is not None or shutdown_requested or busy or server is not None or bot is not None or client is not None or portrait_service is not None:
            return
        if not (BIN / "eve-offline-server.exe").is_file():
            messagebox.showerror("Build required", "Run tools/windows/build.py first.")
            return
        try:
            require_manifest()
        except ValueError as exc:
            messagebox.showinfo("First-run content required", str(exc))
            status.set("Select your client and use Setup & start server, or Prepare / repair client.")
            return
        options = (dev.get(), signup.get())
        use_admin = options[0] or production_admin.get()
        selected = path.get()
        capture_requested = agency_diagnostics.get()
        portrait_options = (portrait_path.get(), portrait_enabled.get())
        use_native_portraits = native_portraits_enabled.get()
        use_native_controls = native_controls_enabled.get()
        def prepare_server():
            server_preflight(selected, use_admin, native=use_native_controls)
            control_path = prepare_control_directory(dev=options[0], native=use_native_controls) if use_admin else None
            diag_path = prepare_diagnostic_directory(native=use_native_controls) if capture_requested else None
            return (*options, control_path, diag_path, prepare_portraits(*portrait_options, world=DEV_WORLD if options[0] else WORLD, native=use_native_portraits))
        status.set("Verifying content bundle, private controls and optional portrait library...")
        work(prepare_server, start_done)

    def stop():
        nonlocal stopping
        if not can_stop_server(server, stopfile, stopping, busy, client, bot):
            return
        try:
            cooperative_stop(server, stopfile)
            stopping = time.monotonic()
            status.set("Saving and stopping server; do not force-close.")
        except OSError:
            messagebox.showerror("Stop failed", "Could not write the stop file. Server left running.")

    def play():
        if recovery_required or shutdown_requested or busy or not ready or server is None or client is not None or stopping or listener_fault:
            return
        try:
            token = login_token(user.get(), password.get())
        except ValueError as exc:
            messagebox.showerror("Account", str(exc))
            return
        selected = path.get()
        use_native_client = native_client_enabled.get()
        def launch_done(result):
            nonlocal client, next_listener_check
            if (recovery_required or shutdown_requested or not ready or server is None or server.poll() is not None
                    or stopping or listener_fault):
                raise ValueError("Local server state changed; launch cancelled.")
            clientdir, block, checked = result
            if not snapshot_fresh(checked):
                raise ValueError("Local listener verification is stale; press Play again.")
            env = os.environ.copy()
            env.update(block["env"])
            try:
                if use_native_client or native_session is not None:
                    client = start_native_client(clientdir, block, token, diagnostic_dir, session=native_session)
                else:
                    client = subprocess.Popen(client_args(clientdir, block, token, diagnostic_dir),
                                              cwd=clientdir, env=env)
            except OSError:
                # Never display a command line containing credentials.
                raise ValueError("Client could not start.") from None
            password.set("")
            next_listener_check = time.monotonic() + LISTENER_CHECK_INTERVAL
            status.set("Client started against the local server." + (" Diagnostics: " + str(diagnostic_dir) if diagnostic_dir is not None else ""))
        server_pid = server.pid
        status.set("Verifying offline client, resources and local server ownership...")
        work(lambda: verified_launch(selected, server_pid, native=active_native_controls), launch_done)

    def start_bots():
        nonlocal bot, bot_stopfile, bot_stopping, bot_log, live_log
        if recovery_required or shutdown_requested or busy or not ready or stopping or control is None or bot is not None:
            return
        if not (BIN / "eve-bots.exe").is_file():
            messagebox.showerror("Bot worker", "Build the native bot executable first.")
            return
        # The server validates the private ACL and the worker checks it again.
        if not (control / "bot-control.token").is_file():
            messagebox.showerror("Bot worker", "The server has not published its control link.")
            return
        runid = uuid.uuid4().hex
        bot_stopfile = (DEV_WORLD if active_dev else WORLD).parent / ("bots-" + runid + ".stop")
        try:
            bot_log = ROOT / "logs/windows" / ("bots-" + runid + ".log")
            args = planned_bot_args(control, bot_stopfile, active_dev, native=active_native_core)
            command = ("supervise-bot", ROOT, control, bot_stopfile, int(active_dev), bot_log) if active_native_supervisor else None
            bot = (native_session.start_child("bot", bot_stopfile, bot_log) if native_session is not None
                   else start_owned_process(args, bot_log, native_command=command))
        except (OSError, ValueError) as exc:
            messagebox.showerror("Bot worker", "Worker could not start. " + str(exc))
            return
        bot_stopping = False
        live_log = bot_log
        status.set("Developer bot worker started." if active_dev else "Production miner worker started; use the dashboard to spawn a new group.")

    def stop_bots():
        nonlocal bot_stopping
        if bot is None or bot_stopping:
            return
        try:
            cooperative_stop(bot, bot_stopfile, existing_ok=True)
            bot_stopping = True
            status.set("Bot worker stopping cooperatively; server remains running.")
        except OSError:
            messagebox.showerror("Bot worker", "Could not write the worker stop marker.")

    def open_dashboard():
        if control is None or not ready or stopping:
            return
        try:
            os.startfile(f"http://{HOST}:{ADMIN_PORT}/")
        except OSError:
            messagebox.showerror("Dashboard", "Open the loopback dashboard in your browser.")

    def open_control():
        if control is None or not ready or stopping:
            return
        try:
            os.startfile(str(control))
        except OSError:
            messagebox.showerror("Control directory", "Private control folder unavailable.")

    def run_diagnostics():
        if busy or server is not None or client is not None or bot is not None:
            return
        selected = path.get()
        status.set("Checking local readiness...")
        def done(report):
            status.set("Diagnostics complete.")
            messagebox.showinfo("Local readiness (not gameplay proof)", report)
        work(lambda: diagnostics(selected), done)

    def session_state():
        return (client is not None, bot is not None, bool(bot_stopping),
                server is not None, bool(stopping), portrait_service is not None)

    def request_session_stop():
        nonlocal shutdown_requested, last_shutdown_state
        if shutdown_requested:
            shutdown_requested = False
            last_shutdown_state = None
            status.set("Session stop sequence cancelled. Any already requested stop continues normally.")
            return
        if busy or not any(session_state()[i] for i in (0, 1, 3, 5)):
            return
        if not messagebox.askyesno("End local session",
                "Close the game client normally when prompted. The launcher will then stop bots, "
                "save and stop the server, and release portraits. No forced server or client exit. Continue?"):
            return
        shutdown_requested = True
        last_shutdown_state = None
        status.set("Ordered session stop requested.")

    def advance_session_stop():
        nonlocal shutdown_requested, last_shutdown_state
        if not shutdown_requested or busy:
            return
        snapshot = session_state()
        if snapshot == last_shutdown_state:
            return
        last_shutdown_state = snapshot
        def check():
            try:
                return shutdown_plan(snapshot, native=active_native_core and native_available), None
            except (OSError, ValueError, subprocess.SubprocessError) as exc:
                return None, str(exc)
        def apply_step(result):
            nonlocal shutdown_requested, last_shutdown_state
            action, error = result
            if not shutdown_requested:
                return
            if session_state() != snapshot:
                last_shutdown_state = None
                return
            if error:
                shutdown_requested = False
                last_shutdown_state = None
                status.set("Session stop paused: native policy unavailable. Use manual stop controls.")
                messagebox.showerror("Session stop", error)
                return
            if action == "close-client":
                status.set("Close the game client normally; session stop continues automatically.")
            elif action == "stop-bots":
                stop_bots()
                if bot is not None and not bot_stopping:
                    shutdown_requested = False
                    last_shutdown_state = None
            elif action == "wait-bots":
                status.set("Waiting for cooperative bot shutdown...")
            elif action == "stop-server":
                stop()
                if server is not None and not stopping:
                    shutdown_requested = False
                    last_shutdown_state = None
            elif action == "wait-server":
                status.set("Waiting for final world save and server shutdown...")
            elif action == "stop-portraits":
                portrait_service.stop()
                status.set("Waiting for portrait listener to release...")
            elif action == "done":
                shutdown_requested = False
                last_shutdown_state = None
                status.set("Session ended. All launcher-owned components have stopped.")
        work(check, apply_step)

    wizard_button = ttk.Button(buttons, text="Setup & start server", command=lambda: guided_setup("prepare", True))
    start_button = ttk.Button(buttons, text="Start server", command=start)
    stop_button = ttk.Button(buttons, text="Stop server", command=stop, style="Stop.TButton")
    play_button = ttk.Button(buttons, text="Play client", command=play, style="Primary.TButton")
    session_stop_button = ttk.Button(buttons, text="End session", command=request_session_stop, style="Stop.TButton")
    for widget in (play_button, start_button, wizard_button, stop_button, session_stop_button):
        widget.pack(side="left", padx=(0, 8))
    ttk.Label(bots_page, text="Bot workers & local administration", style="Section.TLabel").grid(sticky="w")
    ttk.Label(bots_page, text="Start a world with production administration or developer mode enabled to unlock these controls.",
              style="Muted.TLabel", wraplength=850).grid(sticky="w", pady=(4, 12))
    extras = ttk.Frame(bots_page)
    extras.grid(sticky="ew", pady=(0, 10))
    bots_start_button = ttk.Button(extras, text="Start bots", command=start_bots)
    bots_stop_button = ttk.Button(extras, text="Stop bots", command=stop_bots)
    admin_button = ttk.Button(extras, text="Dashboard", command=open_dashboard)
    control_button = ttk.Button(extras, text="Control folder", command=open_control)
    for widget in (bots_start_button, bots_stop_button, admin_button, control_button):
        widget.pack(side="left", padx=(0, 6))
    ttk.Label(setup_page, text="Client preparation & local content", style="Section.TLabel").grid(sticky="w")
    ttk.Label(setup_page, textvariable=path, style="Muted.TLabel", wraplength=850).grid(sticky="w", pady=(4, 8))
    ttk.Label(setup_page, text="Select or change the offline client folder on Play & server. All existing setup and backup confirmations still apply.",
              wraplength=850, style="Muted.TLabel").grid(sticky="w", pady=(0, 12))
    maintenance = ttk.Frame(setup_page)
    maintenance.grid(sticky="ew", pady=(0, 8))
    prepare_button = ttk.Button(maintenance, text="Prepare / repair client", command=guided_setup, style="Primary.TButton")
    plan_button = ttk.Button(maintenance, text="Plan client", command=lambda: guided_setup("plan"))
    verify_button = ttk.Button(maintenance, text="Verify client", command=lambda: guided_setup("verify"))
    restore_button = ttk.Button(maintenance, text="Restore client", command=lambda: guided_setup("restore"))
    content_button = ttk.Button(maintenance, text="Rebuild content only", command=prepare_content)
    for widget in (prepare_button, plan_button, verify_button, restore_button, content_button):
        widget.pack(side="left", padx=(0, 6))
    diagnostics_bar = ttk.Frame(runtime_page)
    diagnostics_bar.grid(sticky="ew", pady=(8, 0))
    diag_button = ttk.Button(diagnostics_bar, text="Diagnostics", command=run_diagnostics)
    diag_button.pack(side="left", padx=(0, 6))
    def open_logs():
        try:
            directory = ROOT / "logs/windows"
            directory.mkdir(parents=True, exist_ok=True)
            os.startfile(str(directory))
        except OSError as exc:
            messagebox.showerror("Logs", str(exc))
    open_logs_button = ttk.Button(diagnostics_bar, text="Open logs", command=open_logs)
    open_logs_button.pack(side="left")
    def open_diagnostic_folder():
        if diagnostic_dir is None:
            return
        try:
            refuse_linked_path(diagnostic_dir)
            os.startfile(str(diagnostic_dir))
        except (OSError, ValueError):
            messagebox.showerror("Agency diagnostics", "Private diagnostics folder unavailable.")
    agency_folder_button = ttk.Button(diagnostics_bar, text="Agency logs", command=open_diagnostic_folder)
    agency_folder_button.pack(side="left", padx=(6, 0))
    log_switch = ttk.Frame(frame)
    log_switch.grid(sticky="w")
    def show_log(which):
        nonlocal live_log
        target = server_log if which == "server" else bot_log
        if target is not None:
            live_log = target
    ttk.Label(log_switch, text="SESSION LOG", style="Section.TLabel").pack(side="left", padx=(0, 12))
    server_log_button = ttk.Button(log_switch, text="Server log", command=lambda: show_log("server"))
    server_log_button.pack(side="left", padx=(0, 6))
    bot_log_button = ttk.Button(log_switch, text="Bot worker log", command=lambda: show_log("bots"))
    bot_log_button.pack(side="left")
    ttk.Label(frame, textvariable=status, wraplength=850, style="Muted.TLabel").grid(sticky="ew", pady=(4, 0))
    log_frame = ttk.Frame(frame)
    log_frame.grid(sticky="nsew", pady=(8, 0))
    frame.rowconfigure(log_frame.grid_info()["row"], weight=1)
    log_frame.columnconfigure(0, weight=1)
    log_frame.rowconfigure(0, weight=1)
    log_view = tk.Text(log_frame, height=8, wrap="word", state="disabled",
                       font=("Consolas", 10), background=DARK["input"],
                       foreground=DARK["text"], insertbackground=DARK["text"],
                       selectbackground=DARK["hover"], selectforeground=DARK["text"],
                       relief="flat", padx=10, pady=8, highlightthickness=1,
                       highlightbackground=DARK["line"], highlightcolor=DARK["accent"])
    log_view.grid(row=0, column=0, sticky="nsew")
    scrollbar = ttk.Scrollbar(log_frame, command=log_view.yview)
    scrollbar.grid(row=0, column=1, sticky="ns")
    log_view.configure(yscrollcommand=scrollbar.set)
    progress = ttk.Progressbar(frame, mode="indeterminate")
    progress.grid(sticky="ew", pady=(6, 0))

    def probe_done(result):
        nonlocal ready
        ok, reason = result
        if not recovery_required and not shutdown_requested and server is not None and server.poll() is None and not stopping:
            if ok:
                ready = True
                status.set("Server ready. " + ("New local accounts allowed." if active_signup
                           else "Existing accounts only; enable registration on restart for a new account."))
            else:
                status.set(reason + " Retrying; see server log below.")

    def local_listener_fault():
        nonlocal listener_fault
        if listener_fault:
            return
        listener_fault = True
        # This is only the directly launched process; never kill by name
        # or touch a live EVE install, other users' processes, or the server.
        if client is not None and client.poll() is None:
            try:
                client.terminate()
            except OSError:
                pass
        status.set("Local game listener ownership lost. Client launch locked for this session.")
        messagebox.showerror("Local server unavailable",
                             "The launcher requested termination of its own client only. "
                             "Close remaining client helpers and stop the server normally.")

    def local_listener_done(ok):
        if not ok:
            local_listener_fault()

    def refresh():
        nonlocal server, client, bot, bot_stopfile, bot_stopping, ready, busy, stopping, stopfile, next_probe, next_listener_check, shown_log, shown_log_signature, portrait_service
        nonlocal shown_portrait_mode, native_session, recovery_required, shutdown_requested
        if native_session is not None and native_session.recovery_required and not recovery_required:
            recovery_required = True
            ready = False
            shutdown_requested = False
            messagebox.showerror("Session recovery required",
                "Native child exit could not be confirmed. Check Task Manager and logs/windows. "
                "New sessions and client maintenance are locked in this launcher instance. "
                "Confirm all old processes are stopped before reopening.")
        if native_session is not None and server is None and client is None and bot is None and native_session.process.poll() is not None:
            native_session = None
        if isinstance(bot, SessionChild) and bot.stop_rejected:
            bot.stop_rejected = False
            bot_stopping = False
            shutdown_requested = False
            status.set("Bot stop refused; inspect logs and retry manually.")
        if isinstance(server, SessionChild) and server.stop_rejected:
            server.stop_rejected = False
            stopping = 0.0
            shutdown_requested = False
            status.set("Server stop refused; inspect logs and retry manually.")
        if portrait_service is not None and not portrait_service.stopping.is_set() and portrait_service.mode != shown_portrait_mode:
            shown_portrait_mode = portrait_service.mode
            portrait_status.set("127.0.0.1:8091 | " + shown_portrait_mode + " | " + portrait_runtime_report)
        if portrait_service is not None and not portrait_service.alive():
            failure = portrait_service.failure
            portrait_service = None
            portrait_status.set("Portrait service stopped." if failure is None else "Portrait service failed: " + failure)
        if bot is not None and bot.poll() is not None:
            code = bot.returncode
            bot_unconfirmed = isinstance(bot, SessionChild) and bot.unconfirmed
            bot_detail = bot.error_tail.decode("utf-8", errors="replace").strip() if isinstance(bot, NativeChild) else ""
            bot = None
            bot_stopping = False
            if bot_stopfile is not None and code == 0:
                try:
                    bot_stopfile.unlink(missing_ok=True)
                except OSError:
                    pass
            status.set(("Bot worker exit unconfirmed." if bot_unconfirmed else f"Bot worker exited ({code}).") + " Logs: logs/windows" + (" | " + bot_detail[-300:] if bot_detail else ""))
        if client is not None and client.poll() is not None:
            code = client.returncode
            client_unconfirmed = isinstance(client, SessionChild) and client.unconfirmed
            native_detail = client.error_tail.decode("utf-8", errors="replace").strip() if isinstance(client, NativeChild) else ""
            client = None
            if not listener_fault:
                hint = (" For a new account, stop and restart with local account creation enabled."
                        if not active_signup else " Use the server log below to diagnose login failures.")
                status.set(("Client exit unconfirmed." if client_unconfirmed else f"Client exited ({code}).") + " Close any remaining client helpers." + hint + (" | " + native_detail[-300:] if native_detail else ""))
        if client is not None and not listener_fault:
            if server is None or server.poll() is not None:
                local_listener_fault()
            elif not busy and time.monotonic() >= next_listener_check:
                next_listener_check = time.monotonic() + LISTENER_CHECK_INTERVAL
                pid = server.pid
                work(lambda: monitor_local_listener(pid, native=active_native_controls), local_listener_done)
        if server is not None:
            code = server.poll()
            if code is not None:
                server_unconfirmed = isinstance(server, SessionChild) and server.unconfirmed
                detail = server.error_tail.decode("utf-8", errors="replace").strip() if isinstance(server, NativeChild) else ""
                server = None
                if portrait_service is not None:
                    portrait_service.stop()
                    portrait_status.set("Stopping portrait service...")
                ready = False
                stopping = 0.0
                if stopfile is not None and code == 0:
                    try:
                        stopfile.unlink(missing_ok=True)
                    except OSError:
                        pass
                if bot is not None:
                    stop_bots()
                status.set(("Server exit unconfirmed." if server_unconfirmed else f"Server exited ({code}).") + " Logs: logs/windows")
                if code != 0:
                    messagebox.showerror("Server exited with an error",
                                         "Inspect logs/windows before restarting; a final save may not be confirmed." + ("\n" + detail if detail else ""))
            elif isinstance(server, NativeChild) and server.handshake_error:
                ready = False
                status.set("Native supervisor PID handshake failed; cooperative stop requested. Inspect server log before retrying.")
            elif stopping and time.monotonic() - stopping > 30:
                status.set("Server still saving/stopping. No forced termination performed.")
            elif not shutdown_requested and not stopping and not ready:
                if time.monotonic() - started > 120:
                    status.set("Server greeting not received. Check logs/windows; no force-stop performed.")
                if not busy and server.pid is not None and time.monotonic() >= next_probe:
                    next_probe = time.monotonic() + 5
                    pid, admin_run = server.pid, control is not None
                    work(lambda: probe_server(pid, admin_run, native=active_native_controls), probe_done)
        try:
            done, value, error = results.get_nowait()
        except queue.Empty:
            pass
        else:
            busy = False
            try:
                if error:
                    raise ValueError(error)
                done(value)
            except (OSError, ValueError, RuntimeError) as exc:
                status.set("Operation failed.")
                messagebox.showerror("Space Offline", str(exc))
        advance_session_stop()
        idle = not recovery_required and not shutdown_requested and server is None and not busy and client is None and bot is None and portrait_service is None and native_session is None
        session_stop_button.configure(text="Cancel end session" if shutdown_requested else "End session",
                                      state="normal" if shutdown_requested or (not busy and any(session_state()[i] for i in (0, 1, 3, 5))) else "disabled")
        for widget in (portrait_check, portrait_entry, portrait_browse, portrait_remember, portrait_scan, contract_button):
            widget.configure(state="normal" if idle else "disabled")
        portrait_preview.configure(state="normal" if portrait_service is not None and portrait_service.alive()
                                   and not portrait_service.stopping.is_set() else "disabled")
        for widget in (wizard_button, prepare_button, plan_button, verify_button, restore_button,
                       content_button, browse_button, remember_button, path_entry):
            widget.configure(state="normal" if idle else "disabled")
        start_button.configure(state="normal" if idle else "disabled")
        diag_button.configure(state="normal" if idle else "disabled")
        signup_check.configure(state="normal" if idle else "disabled")
        agency_check.configure(state="normal" if idle else "disabled")
        native_check.configure(state="normal" if idle and native_available else "disabled")
        native_supervisor_check.configure(state="normal" if idle and native_available else "disabled")
        integrated_check.configure(state="normal" if idle and native_available else "disabled")
        native_portraits_check.configure(state="normal" if idle and native_available else "disabled")
        native_controls_check.configure(state="normal" if idle and native_available else "disabled")
        native_client_check.configure(state="normal" if native_available and native_session is None and not busy and client is None and not stopping else "disabled")
        agency_folder_button.configure(state="normal" if diagnostic_dir is not None else "disabled")
        dev_check.configure(state="normal" if idle else "disabled")
        admin_check.configure(state="normal" if idle and not dev.get() else "disabled")
        controls_ready = not recovery_required and control is not None and ready and server is not None and not stopping
        bots_start_button.configure(state="normal" if not shutdown_requested and controls_ready and not busy and bot is None else "disabled")
        bots_stop_button.configure(state="normal" if bot is not None and not bot_stopping else "disabled")
        admin_button.configure(state="normal" if controls_ready else "disabled")
        control_button.configure(state="normal" if controls_ready else "disabled")
        stop_button.configure(state="normal" if can_stop_server(server, stopfile, stopping, busy, client, bot) else "disabled")
        play_button.configure(state="normal" if not recovery_required and not shutdown_requested and ready and not listener_fault and not stopping and not busy and client is None else "disabled")
        state_text.set(("RECOVERY REQUIRED | " if recovery_required else "") + "Server: " + ("stopped" if server is None else "saving" if stopping else "ready" if ready else "starting")
                       + " | Client: " + ("running" if client is not None else "closed")
                       + " | Bots: " + ("running" if bot is not None else "stopped")
                       + (" | " + ("Developer" if active_dev else "Production admin" if control is not None else "Solo")
                          + " | Accounts: " + ("new allowed" if active_signup else "existing only") if server is not None else ""))
        if busy or (server is not None and not ready and not stopping):
            progress.step(8)
        else:
            progress["value"] = 0
        if live_log is not None:
            try:
                info = live_log.stat()
                signature = (live_log, info.st_size, info.st_mtime_ns, info.st_ctime_ns)
                if signature != shown_log_signature:
                    new_log = tail_log(live_log)
                    shown_log_signature = signature
                else:
                    new_log = shown_log
            except OSError:
                shown_log_signature = None
                new_log = ""
            if new_log != shown_log:
                shown_log = new_log
                log_view.configure(state="normal")
                log_view.delete("1.0", "end")
                log_view.insert("end", new_log)
                log_view.see("end")
                log_view.configure(state="disabled")
        window.after(500, refresh)

    def close():
        if busy or client is not None or server is not None or bot is not None or portrait_service is not None or native_session is not None:
            messagebox.showinfo("Close", "Close the client, stop bots, stop the server cleanly, then close the launcher.")
        else:
            if recovery_required:
                messagebox.showwarning("Session recovery", "Check Task Manager and logs/windows. Confirm previous game processes have stopped before reopening.")
            elif listener_fault:
                messagebox.showwarning("Local server", "Close any remaining client helpers before restarting.")
            window.destroy()
    window.protocol("WM_DELETE_WINDOW", close)
    refresh()
    if ui_smoke:
        # Build the real GUI, never invoke a command or open a game listener.
        # Select every page and check all pre-existing action controls and the
        # initial disabled state of operations that require an owned process.
        required = {
            "Play & server": (path_entry, browse_button, remember_button, signup_check, admin_check, dev_check,
                              wizard_button, start_button, stop_button, play_button, session_stop_button),
            "Client setup": (prepare_button, plan_button, verify_button, restore_button, content_button),
            "Bots & admin": (bots_start_button, bots_stop_button, admin_button, control_button),
            "Portraits": (portrait_check, portrait_entry, portrait_browse, portrait_remember,
                          portrait_scan, portrait_preview, contract_button),
            "Runtime & diagnostics": (agency_check, native_check, native_supervisor_check, native_portraits_check,
                                      native_controls_check, native_client_check, integrated_check, carbon_check, diag_button,
                                      open_logs_button, agency_folder_button),
        }
        try:
            for title, widgets in required.items():
                page = pages[title]
                notebook.select(page)
                window.update_idletasks()
                for widget in widgets:
                    if not widget.winfo_exists() or not str(widget).startswith(str(page) + "."):
                        raise ValueError("Launcher feature missing from page: " + title)
            for widget in (play_button, stop_button, session_stop_button, bots_start_button, bots_stop_button, admin_button,
                           control_button, portrait_preview, agency_folder_button, carbon_check):
                if not widget.instate(("disabled",)):
                    raise ValueError("Unsafe initial GUI action state")
            if not all(widget.winfo_exists() for widget in (log_view, server_log_button, bot_log_button, progress)):
                raise ValueError("Persistent log controls missing")
            print("PASS: dark launcher GUI, five pages, existing controls plus End session and integrated session")
        finally:
            window.destroy()
        return
    window.mainloop()


if __name__ == "__main__":
    if sys.argv[1:] not in ([], ["--ui-smoke"]):
        raise SystemExit("Usage: launcher.py [--ui-smoke]")
    main(ui_smoke=sys.argv[1:] == ["--ui-smoke"])
