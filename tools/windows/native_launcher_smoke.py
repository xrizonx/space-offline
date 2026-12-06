"""Compare packaged native plans with the legacy policy; start no game processes."""
import importlib.util
import itertools
from pathlib import Path
import subprocess
import sys
import tempfile
import time

spec = importlib.util.spec_from_file_location("launcher", Path(__file__).with_name("launcher.py"))
launcher = importlib.util.module_from_spec(spec)
spec.loader.exec_module(launcher)

def supervisor_fixture(binary):
    # Real process ownership, not a mock. The child is a bounded native
    # fixture, not the server, and exits 7 only after the stop marker exists.
    with tempfile.TemporaryDirectory(prefix="launcher fixture ") as tmp:
        root = Path(tmp)
        child = launcher.NativeChild(("supervise-fixture", root), binary=binary)
        try:
            deadline = time.monotonic() + 5
            while child.pid is None and child.poll() is None and time.monotonic() < deadline:
                time.sleep(0.05)
            if child.pid is None or child.pid == child.process.pid:
                raise ValueError("Native supervisor did not report actual child PID")
            if (root / "fixture.stop").exists():
                raise ValueError("Unexpected stop marker before request")
            child.request_stop()
            code = child.process.wait(timeout=12)
            if code != 7 or not (root / "fixture.stop").is_file():
                raise ValueError("Native supervisor lost cooperative stop/exit status")
            log = (root / "fixture.log").read_text(encoding="utf-8")
            if "fixture-start" not in log or "fixture-stop" not in log:
                raise ValueError("Native supervisor lost child output")
            # Repeat against existing paths: must refuse without modifying them.
            result = subprocess.run([str(binary), "supervise-fixture", str(root)],
                                    input=b"", capture_output=True, timeout=5)
            if result.returncode == 0 or result.stdout or (root / "fixture.log").read_text(encoding="utf-8") != log:
                raise ValueError("Supervisor did not refuse existing destinations")
        finally:
            child.request_stop()
            child.process.wait(timeout=12)
    print("PASS: real native fixture PID, cooperative shutdown, logs, exit code and collision refusal")


def portrait_fixture(binary):
    import http.client
    with tempfile.TemporaryDirectory(prefix="native portraits ") as tmp:
        root = Path(tmp)
        folder, bundle, world = root / "library", root / "bundle", root / "world.dat"
        folder.mkdir()
        (bundle / "agents").mkdir(parents=True)
        (bundle / "agents/agents.tsv").write_text("#agent_id\tlevel\n3020089\t1\n3020090\t2\n3020091\t1\n3020092\t1\n3020093\t1\n", encoding="utf-8")
        world.write_text("eve-offline-world 2\ncharacter\t90000001\t1000\t42\tPilot\ncharacter\t90000002\t1001\t-\tUnowned\n", encoding="utf-8")
        jpg = b"\xff\xd8\xffsynthetic\xff\xd9"
        png = b"\x89PNG\r\n\x1a\nsyntheticIEND\xaeB\x60\x82"
        for name, data in (("3020089_128.jpg", jpg), ("3020090.png", png),
                           ("3020091.jpg", b"bad"), ("9999999.jpg", jpg),
                           ("90000001_256.jpg", jpg), ("90000002.jpg", jpg),
                           ("3020089_77.jpg", jpg)):
            (folder / name).write_bytes(data)
        (folder / "3020092").mkdir()
        (folder / "3020092/64.jpg").write_bytes(jpg)
        for name in ("a", "雪"):
            (folder / name).mkdir()
            (folder / name / "3020093_128.jpeg").write_bytes(jpg)
        original = launcher.portraits.Library(folder, launcher.portraits.agent_ids(bundle), launcher.portraits.player_ids(world))
        native = launcher.native_portrait_library(folder, bundle, world, binary=binary)
        if native.stats != original.stats or native.index != original.index:
            raise ValueError("Native portrait index differs from Python reference")
        service = launcher.portraits.PortraitService(native, 0)
        try:
            conn = http.client.HTTPConnection("127.0.0.1", service.port, timeout=5)
            try:
                for route, expected in (("/Character/90000001_256.jpg", 200),
                                        ("/Character/3020092_64.jpg", 200),
                                        ("/Character/3020093_128.jpg", 404)):
                    conn.request("GET", route)
                    response = conn.getresponse()
                    if response.status != expected:
                        raise ValueError("Native portrait index HTTP mismatch")
                    response.read()
            finally:
                conn.close()
        finally:
            service.stop()
            service.thread.join(7)
        if service.alive():
            raise ValueError("Portrait listener failed to stop")
    print("PASS: native portrait index matches legacy coverage, paths and HTTP results")


def settings_fixture(binary):
    with tempfile.TemporaryDirectory(prefix="native preferences ") as tmp:
        root = Path(tmp)
        target = root / "var/windows/launcher-settings.json"
        portrait = root / "var/windows/portrait-settings.json"
        if launcher.native_preferences_read("client", root=root, binary=binary) != "":
            raise ValueError("Missing settings not empty")
        folder = "F:\\Offline 雪\\😀"
        launcher.native_preferences_write("client", folder, root=root, binary=binary)
        if launcher.load_settings(target) != folder:
            raise ValueError("Legacy client preference cannot read Rust output")
        stamp = target.stat().st_mtime_ns
        launcher.native_preferences_write("client", folder, root=root, binary=binary)
        if target.stat().st_mtime_ns != stamp:
            raise ValueError("Identical preference caused unnecessary write")
        launcher.save_portrait_settings(folder, True, portrait)
        if launcher.native_preferences_read("portrait", root=root, binary=binary) != (folder, True):
            raise ValueError("Rust cannot read legacy portrait preferences")
        launcher.native_preferences_write("portrait", folder, False, root=root, binary=binary)
        if launcher.load_portrait_settings(portrait) != (folder, False):
            raise ValueError("Legacy portrait preference cannot read native replacement")
        before = portrait.read_bytes()
        result = subprocess.run([str(binary), "prefs-write", str(root), "portrait", "", "1"],
                                capture_output=True, timeout=10)
        if result.returncode == 0 or portrait.read_bytes() != before:
            raise ValueError("Invalid preference mutated existing file")
    print("PASS: shared native/legacy settings, Unicode, no-op writes, atomic replacement and refusal")


def listener_fixture(binary):
    import socket
    import os
    if os.name != "nt":
        return
    # Do not attach to or stop an existing game. Check an isolated fixture
    # only if the expected test port is available.
    with socket.socket() as sock:
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
        sock.bind(("127.0.0.1", 26000))
        sock.listen()
        launcher.native_command("listener-owned", 26000, os.getpid(), binary=binary, timeout=12)
        launcher.native_command("listeners-owned", os.getpid(), 0, binary=binary, timeout=12)
        with socket.socket() as dashboard:
            dashboard.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
            dashboard.bind(("127.0.0.1", 8090))
            dashboard.listen()
            launcher.native_command("listeners-owned", os.getpid(), 1, binary=binary, timeout=12)
            wrong_owner = subprocess.run([str(binary), "listeners-owned", "1", "1"],
                                         capture_output=True, timeout=12)
            if wrong_owner.returncode == 0:
                raise ValueError("Wrong listener owner accepted")
        missing = subprocess.run([str(binary), "listeners-owned", str(os.getpid()), "1"],
                                 capture_output=True, timeout=12)
        if missing.returncode == 0:
            raise ValueError("Missing dashboard listener accepted")
        wrong = subprocess.run([str(binary), "listener-owned", "26000", "0"], capture_output=True, timeout=12)
        if wrong.returncode == 0:
            raise ValueError("Invalid PID accepted")
    print("PASS: native Windows listener ownership fixture")


def client_runtime_fixture(binary):
    import json
    # Cross-check the fixed Rust/Python launch contract against the pinned
    # manifest, rather than launching any proprietary client in CI.
    manifest = json.loads((launcher.ROOT / "tools/patches/3720952.json").read_text(encoding="utf-8"))
    launch = manifest["launch"]
    expected_env = {k: v.replace("{server}", "127.0.0.1") for k, v in launch["env"].items()}
    if launcher.NATIVE_CLIENT_FLAGS != launch["args"] or launcher.NATIVE_CLIENT_ENV != expected_env:
        raise ValueError("Native client launch contract diverges from manifest")
    for mode in ("normal", "wait"):
        child = launcher.NativeChild(("client-supervisor-fixture", mode), binary=binary)
        try:
            deadline = time.monotonic() + 5
            while child.pid is None and child.poll() is None and time.monotonic() < deadline:
                time.sleep(0.05)
            if child.pid is None or child.pid == child.process.pid:
                raise ValueError("Native client supervisor did not report actual child PID")
            if mode == "wait":
                child.terminate()
                if child.process.wait(timeout=5) == 9:
                    raise ValueError("Client supervisor failed to stop the owned fixture")
            elif child.process.wait(timeout=5) != 9:
                raise ValueError("Native client normal exit code not preserved")
        finally:
            child.request_stop()
            child.process.wait(timeout=12)
    with tempfile.TemporaryDirectory(prefix="native log ") as tmp:
        file = Path(tmp) / "fixture 雪.log"
        file.write_bytes(b"x" * 100000 + b"end")
        tail = launcher.native_command("log-tail", file, 3, binary=binary).stdout
        if tail != b"end":
            raise ValueError("Native bounded log tail mismatch")
    print("PASS: native client owned-child lifecycle and bounded log reader")


def native_http_fixture(binary):
    with tempfile.TemporaryDirectory(prefix="native http ") as tmp:
        root = Path(tmp)
        folder, bundle, world = root / "library", root / "bundle", root / "world.dat"
        folder.mkdir()
        (bundle / "agents").mkdir(parents=True)
        (bundle / "agents/agents.tsv").write_text("#agent_id\tlevel\n3020089\t1\n", encoding="utf-8")
        world.write_text("eve-offline-world 2\ncharacter\t90000001\t1000\t42\tPilot\n", encoding="utf-8")
        jpg = b"\xff\xd8\xffsynthetic\xff\xd9"
        (folder / "3020089_128.jpg").write_bytes(jpg)
        (folder / "90000001.jpg").write_bytes(jpg)
        for method, route, status, body in [
            ("GET", "/Character/3020089_128.jpg", 200, jpg),
            ("GET", "/characters/90000001/portrait?size=256", 200, jpg),
            ("HEAD", "/Character/3020089_128.jpg", 200, b""),
            ("GET", "/Character/9999999_128.jpg", 404, None),
            ("POST", "/Character/3020089_128.jpg", 405, None),
        ]:
            request = f"{method} {route} HTTP/1.1\r\nHost: localhost\r\n\r\n".encode()
            result = subprocess.run([str(binary), "portrait-http-fixture", str(folder), str(bundle), str(world)],
                                    input=request, capture_output=True, check=True, timeout=15)
            headers, actual = result.stdout.split(b"\r\n\r\n", 1)
            if not headers.startswith(f"HTTP/1.1 {status} ".encode()) or (body is not None and actual != body):
                raise ValueError("Native HTTP fixture mismatch")
            if status == 200 and f"Content-Length: {len(jpg)}".encode() not in headers:
                raise ValueError("Native HTTP fixture incorrect image length")
    print("PASS: native portrait HTTP GET/HEAD, player fallback, missing image and method refusal")


def persistent_portrait_fixture(binary):
    import http.client
    with tempfile.TemporaryDirectory(prefix="persistent portrait ") as tmp:
        folder = Path(tmp)
        jpg = b"\xff\xd8\xffsynthetic\xff\xd9"
        png = b"\x89PNG\r\n\x1a\nsyntheticIEND\xaeB\x60\x82"
        (folder / "3020089_128.jpg").write_bytes(jpg)
        (folder / "90000001.png").write_bytes(png)
        library = launcher.portraits.Library(folder, {3020089}, {90000001})
        def wait_active(service):
            deadline = time.monotonic() + 10
            while service.mode == "Native HTTP engine starting" and service.alive() and time.monotonic() < deadline:
                time.sleep(0.05)
            if service.mode != "Native HTTP engine active":
                raise ValueError("Persistent native portrait worker did not initialize")
            return service.engine.process
        service = launcher.portraits.PortraitService(library, 0, native_binary=binary)
        try:
            process = wait_active(service)
            try:
                other = launcher.portraits.PortraitService(library, service.port)
            except OSError:
                pass
            else:
                other.stop()
                other.thread.join(7)
                raise ValueError("Native portrait adapter lost exclusive port")
            def request(method, path, expected, body=None):
                conn = http.client.HTTPConnection("127.0.0.1", service.port, timeout=12)
                try:
                    conn.request(method, path)
                    response = conn.getresponse()
                    data = response.read()
                    if response.status != expected or (body is not None and data != body):
                        raise ValueError("Persistent portrait response mismatch")
                    return response.getheader("Content-Length")
                finally:
                    conn.close()
            request("GET", "/Character/3020089_128.jpg", 200, jpg)
            request("GET", "/characters/90000001/portrait?size=256", 200, png)
            if request("HEAD", "/Character/3020089_128.jpg", 200, b"") != str(len(jpg)):
                raise ValueError("Native HEAD length mismatch")
            request("GET", "/Character/9999999_128.jpg", 404)
            if service.engine.process is not process or process.poll() is not None:
                raise ValueError("Native worker was not reused")
            (folder / "3020089_128.jpg").write_bytes(b"invalid")
            request("GET", "/Character/3020089_128.jpg", 404)
            (folder / "3020089_128.jpg").write_bytes(jpg)
            process.kill()
            process.wait(timeout=5)
            request("GET", "/Character/3020089_128.jpg", 200, jpg)
            if "fallback" not in service.mode:
                raise ValueError("Native worker failure not reported")
        finally:
            service.stop()
            service.thread.join(25)
        if service.alive() or service.failure is not None:
            raise ValueError("Portrait service failed to shut down")
        service = launcher.portraits.PortraitService(library, 0, native_binary=binary)
        try:
            process = wait_active(service)
        finally:
            service.stop()
            service.thread.join(25)
        if service.alive() or service.failure is not None or process.poll() != 0:
            raise ValueError("Native portrait EOF shutdown failed")
    print("PASS: persistent Rust portrait HTTP, exclusive port, reuse, mutation, fallback and EOF shutdown")


def desktop_portrait_transport_fixture(binary):
    import http.client
    import os
    import socket
    import threading
    import queue
    with tempfile.TemporaryDirectory(prefix="desktop portraits ") as tmp:
        root = Path(tmp)
        folder = root / "images"
        folder.mkdir()
        agents = root / "bundle" / "agents"
        agents.mkdir(parents=True)
        (agents / "agents.tsv").write_text("agent_id\n3020089\n", encoding="utf-8")
        jpg = b"\xff\xd8\xffsynthetic\xff\xd9"
        (folder / "3020089_128.jpg").write_bytes(jpg)
        # Exercise the real roster worker without the HTTP adapter, with
        # plain binary stdin and the .NET UTF-8 preamble case.
        import struct
        hello = b"SO-PORTRAIT-2"
        request = b"GET /Character/3020089_128.jpg HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n"
        frame = lambda b: struct.pack("<I", len(b)) + b
        for preamble in (b"", b"\xef\xbb\xbf"):
            run = subprocess.run([str(binary), "portrait-roster-worker", str(folder),
                                  str(root / "bundle"), str(root / "missing-world")],
                                 input=preamble + frame(hello) + frame(request),
                                 capture_output=True, timeout=15, check=True)
            size = struct.unpack_from("<I", run.stdout)[0]
            if run.stdout[4:4+size] != b"READY portrait-worker-2":
                raise ValueError("Roster handshake did not return v2 readiness")
            at = 4 + size
            n = struct.unpack_from("<I", run.stdout, at)[0]
            reply = run.stdout[at+4:]
            if len(reply) != n or not reply.startswith(b"HTTP/1.1 200") or not reply.endswith(jpg):
                raise ValueError("Roster framing or HTTP response mismatch")
        env = os.environ.copy()
        env.update(SPACE_OFFLINE_PORTRAIT_BINARY=str(binary),
                   SPACE_OFFLINE_PORTRAIT_FOLDER=str(folder),
                   SPACE_OFFLINE_PORTRAIT_BUNDLE=str(root / "bundle"),
                   SPACE_OFFLINE_PORTRAIT_WORLD=str(root / "missing-world"))
        shell = Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"
        script = launcher.ROOT / "tools/windows/native_portrait_transport.ps1"
        diagnostic = root / "transport-stderr.log"
        errfile = diagnostic.open("wb")
        proc = subprocess.Popen([str(shell), "-NoLogo", "-NoProfile", "-NonInteractive", "-File", str(script)],
                                env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=errfile)
        try:
            results = queue.Queue(maxsize=1)
            reader = threading.Thread(target=lambda: results.put(proc.stdout.readline(128)), daemon=True)
            reader.start()
            if results.get(timeout=25).strip() != b"READY 8091":
                raise ValueError("Desktop portrait listener did not become ready")
            with socket.socket() as other:
                other.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
                try:
                    other.bind(("127.0.0.1", 8091))
                except OSError:
                    pass
                else:
                    raise ValueError("Desktop portrait listener not exclusive")
            for method, url, expected, body in (
                ("GET", "/Character/3020089_128.jpg", 200, jpg),
                ("HEAD", "/Character/3020089_128.jpg", 200, b""),
                ("GET", "/Character/9999999_128.jpg", 404, None),
            ):
                conn = http.client.HTTPConnection("127.0.0.1",8091,timeout=6)
                try:
                    conn.request(method,url)
                    response=conn.getresponse()
                    data=response.read()
                    if response.status != expected or (body is not None and data != body):
                        raise ValueError(f"Desktop portrait response mismatch: {method} {url}, status {response.status}, bytes {len(data)}")
                finally:
                    conn.close()
            # Fragmented header should exercise the same persistent worker.
            with socket.create_connection(("127.0.0.1", 8091), timeout=6) as split:
                split.sendall(b"GET /Character/3020089_128.jpg HTTP/1.1\r\nHost: 127.0.0.1")
                time.sleep(0.15)
                split.sendall(b":8091\r\n\r\n")
                response = http.client.HTTPResponse(split)
                response.begin()
                if response.status != 200 or response.read() != jpg:
                    raise ValueError("Fragmented portrait request failed")
                response.close()
            # Closing the owned control pipe while an HTTP header is incomplete
            # must not report a transport failure or wait for the header deadline.
            with socket.create_connection(("127.0.0.1", 8091), timeout=6) as partial:
                partial.sendall(b"GET /Character/3020089_128.jpg HTTP/1.1\r\n")
                time.sleep(0.15)
                proc.stdin.close()
                if proc.wait(timeout=15) != 0:
                    raise ValueError("Desktop portrait shutdown failed")
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait(timeout=5)
            if not proc.stdin.closed:
                proc.stdin.close()
            proc.stdout.close()
            errfile.close()
            with diagnostic.open("rb") as trace:
                trace.seek(max(0, diagnostic.stat().st_size - 8192))
                detail = trace.read().decode("utf-8", errors="replace")
                if detail:
                    print("Portrait transport diagnostic:", detail, file=sys.stderr)
        if "Portrait transport failed:" in detail:
            raise ValueError("Cooperative portrait shutdown reported a transport failure")
        with socket.socket() as probe:
            probe.settimeout(1)
            if probe.connect_ex(("127.0.0.1",8091)) == 0:
                raise ValueError("Desktop portrait port remained active")
    print("PASS: desktop portrait exclusive listener, GET/HEAD, missing image and EOF")


def integrated_session_fixture(binary):
    with tempfile.TemporaryDirectory(prefix="integrated session ") as tmp:
        root = Path(tmp)
        session = launcher.NativeSession(("session-fixture", root), binary=binary)
        def wait_started(child):
            deadline = time.monotonic() + 5
            while child.pid is None and child.poll() is None and time.monotonic() < deadline:
                time.sleep(0.05)
            if child.pid is None or child.pid == session.process.pid:
                raise ValueError("Integrated child PID missing")
        try:
            wait_started(session.server)
            bot = session.start_child("bot", "", "")
            wait_started(bot)
            client = session.start_child("client", "", "")
            wait_started(client)
            if len({session.server.pid, bot.pid, client.pid}) != 3:
                raise ValueError("Integrated child handles not distinct")
            # Refuse server stop while the client/bot are active.
            session.server.request_stop()
            deadline = time.monotonic() + 2
            while session.server.stop_sent and time.monotonic() < deadline:
                time.sleep(0.05)
            if session.server.stop_sent or (root / "server.stop").exists():
                raise ValueError("Integrated session allowed out-of-order server stop")
            # Simulate GUI pipe loss. Native controller drains in order.
            session.close_input()
            if session.process.wait(timeout=15) != 0:
                raise ValueError("Integrated session controller did not drain")
            session.reader.join(3)
            if session.recovery_required:
                raise ValueError("Clean integrated drain marked unconfirmed")
            if bot.poll() != 7 or session.server.poll() != 7 or client.poll() is None:
                raise ValueError("Integrated session lost child exit status")
            if not (root / "bot.stop").is_file() or not (root / "server.stop").is_file():
                raise ValueError("Integrated cooperative markers missing")
            if (root / "server.stop").stat().st_mtime_ns < (root / "bot.stop").stat().st_mtime_ns:
                raise ValueError("Integrated session stop order reversed")
        finally:
            session.close_input()
            session.process.wait(timeout=15)
            session.reader.join(3)
    print("PASS: integrated native session actual PIDs, refusal, EOF and ordered cooperative drain")
    result = subprocess.run([str(binary), "server-ready", str(launcher.ROOT), "0", "0"],
                            capture_output=True, timeout=12)
    if result.returncode == 0:
        raise ValueError("Native readiness accepted invalid PID")


def integrated_malformed_command_fixture(binary):
    with tempfile.TemporaryDirectory(prefix="native malformed session ") as tmp:
        root = Path(tmp)
        session = launcher.NativeSession(("session-fixture", root), binary=binary)
        try:
            deadline = time.monotonic() + 5
            while session.server.pid is None and session.server.poll() is None and time.monotonic() < deadline:
                time.sleep(0.05)
            if session.server.pid is None:
                raise ValueError("Malformed-command fixture did not start")
            # Zero-length command frame is a protocol fault. The controller
            # must drain without needing the writer to close the pipe.
            session.process.stdin.write(b"\0\0\0\0")
            session.process.stdin.flush()
            if session.process.wait(timeout=12) != 0:
                raise ValueError("Malformed command did not drain native session")
            session.reader.join(3)
            if session.server.poll() != 7 or session.recovery_required or not (root / "server.stop").is_file():
                raise ValueError("Malformed command lost cooperative exit")
            if (root / "bot.log").exists() or (root / "client.log").exists():
                raise ValueError("Unexpected child started during protocol failure")
        finally:
            session.close_input()
            session.process.wait(timeout=15)
            session.reader.join(3)
    print("PASS: integrated malformed command drains owned server without forced termination")


def shutdown_fixture(binary):
    for state, expected in [
        ((1, 1, 0, 1, 0, 1), "close-client"),
        ((0, 1, 0, 1, 0, 1), "stop-bots"),
        ((0, 1, 1, 1, 0, 1), "wait-bots"),
        ((0, 0, 0, 1, 0, 1), "stop-server"),
        ((0, 0, 0, 1, 1, 1), "wait-server"),
        ((0, 0, 0, 0, 0, 1), "stop-portraits"),
        ((0, 0, 0, 0, 0, 0), "done"),
    ]:
        actual = launcher.shutdown_plan(tuple(map(bool, state)), native=True, binary=binary)
        if actual != expected:
            raise ValueError("Native session shutdown order mismatch")
    print("PASS: ordered native session shutdown policy")


def bundle_integrity_fixture(binary):
    import hashlib
    with tempfile.TemporaryDirectory(prefix="native bundle ") as tmp:
        root = Path(tmp)
        tools = root / "tools"
        tools.mkdir()
        (tools / "content.py").write_bytes(b"# synthetic extractor\n")
        bundle = root / "out/content"
        bundle.mkdir(parents=True)
        content = b"# synthetic fixture\r\n1\tvalue\r\n2\tvalue\n"
        digest = hashlib.sha256(content).hexdigest()
        extractor = hashlib.sha256((tools / "content.py").read_bytes()).hexdigest()
        files = ["universe/celestials.tsv", "belts/rocks.tsv", "planets/pi-statics.tsv",
                 "types/typedata.tsv", "types/skills.tsv"]
        for rel in files:
            path = bundle / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(content)
        data_hash = hashlib.sha256("".join(f"{rel}\t{digest}\n" for rel in sorted(files)).encode()).hexdigest()
        authored = root / "authored.tsv"
        authored.write_bytes(b"synthetic\n")
        input_hash = hashlib.sha256(authored.read_bytes()).hexdigest()
        manifest = bundle / "MANIFEST.tsv"
        valid = (f"format\t1.9\nclient_build\t3720952\nsystems\tall\nextractor\t{extractor}\ndata_hash\t{data_hash}\n"
                 + "".join(f"file\t{rel}\t2\t{digest}\t\n" for rel in files)
                 + f"input\tauthored.tsv\t{input_hash}\n")
        manifest.write_text(valid, encoding="utf-8")
        launcher.verify_native_bundle(root=root, binary=binary)
        def refused():
            try:
                launcher.verify_native_bundle(root=root, binary=binary)
            except ValueError:
                return
            raise ValueError("Native bundle accepted corrupted or invalid fixture")
        (bundle / files[0]).write_bytes(content + b"unexpected\n")
        refused()
        (bundle / files[0]).write_bytes(content)
        authored.write_bytes(b"changed\n")
        refused()
        authored.write_bytes(b"synthetic\n")
        manifest.write_text(valid + f"file\t{files[0].upper()}\t2\t{digest}\t\n", encoding="utf-8")
        refused()
        manifest.write_text(valid + f"input\t../outside\t{input_hash}\n", encoding="utf-8")
        refused()
        manifest.write_text(valid, encoding="utf-8")
        (root / "out/content-preparation.pending").touch()
        refused()
        (root / "out/content-preparation.pending").unlink()
        (tools / "content.py").write_bytes(b"# changed extractor\n")
        refused()
    print("PASS: native content integrity matches hashlib, rejects stale inputs, duplicates, traversal and interrupted preparation")


def client_provenance_fixture(binary):
    import hashlib
    with tempfile.TemporaryDirectory(prefix="native client provenance ") as tmp:
        base=Path(tmp)
        root=base / "server"
        tools=root / "tools"
        tools.mkdir(parents=True)
        (tools / "content.py").write_bytes(b"# synthetic\n")
        extractor=hashlib.sha256((tools / "content.py").read_bytes()).hexdigest()
        bundle=root / "out/content"
        bundle.mkdir(parents=True)
        client=base / "tq-offline"
        (client / "bin64").mkdir(parents=True)
        (client / "bin64/exefile.exe").write_bytes(b"synthetic not executable")
        (client / "start.ini").write_text("build=3720952\n", encoding="utf-8")
        (client / "code.ccp").write_bytes(b"synthetic archive")
        provenance=root / "out/pyc-source.sha256"
        provenance.write_text(hashlib.sha256((client / "code.ccp").read_bytes()).hexdigest(), encoding="ascii")
        pyc=root / "out/pyc/example.pyc"
        pyc.parent.mkdir()
        pyc.write_bytes(b"synthetic bytecode")
        pyc_md5=hashlib.md5(pyc.read_bytes(), usedforsecurity=False).hexdigest()
        resource=base / "ResFiles/aa/fixture"
        resource.parent.mkdir(parents=True)
        resource.write_bytes(b"synthetic resource")
        resource_md5=hashlib.md5(resource.read_bytes(), usedforsecurity=False).hexdigest()
        index=client / "resfileindex.txt"
        index_text=f"res:/fixture,aa/fixture,{resource_md5},18,18\n"
        index.write_text(index_text, encoding="utf-8")
        files=["universe/celestials.tsv","belts/rocks.tsv","planets/pi-statics.tsv","types/typedata.tsv","types/skills.tsv"]
        payload=b"# fixture\n1\n"
        checksum=hashlib.sha256(payload).hexdigest()
        for rel in files:
            path=bundle / rel
            path.parent.mkdir(parents=True,exist_ok=True)
            path.write_bytes(payload)
        manifest=bundle / "MANIFEST.tsv"
        manifest.write_text(f"format\t1.9\nclient_build\t3720952\nsystems\tall\nextractor\t{extractor}\n"
                            + "".join(f"file\t{rel}\t1\t{checksum}\t\n" for rel in files)
                            + f"source\tpyc:example.pyc\t{pyc_md5}\nsource\tres:/fixture\t{resource_md5.upper()}\n",
                            encoding="utf-8")
        def check(full=False):
            launcher.verify_native_bundle(root=root,binary=binary,client=client,full=full)
        def refused():
            try:
                check()
            except ValueError:
                return
            raise ValueError("Native source provenance accepted invalid fixture")
        check(True)
        check()
        pyc.write_bytes(b"changed")
        refused()
        pyc.write_bytes(b"synthetic bytecode")
        archive=client / "code.ccp"
        archive.write_bytes(b"changed")
        refused()
        archive.write_bytes(b"synthetic archive")
        provenance.unlink()
        refused()
        provenance.write_text(hashlib.sha256(archive.read_bytes()).hexdigest(),encoding="ascii")
        index.write_text(index_text+index_text,encoding="utf-8")
        refused()
        index.write_text(index_text.replace(resource_md5,"0"*32),encoding="utf-8")
        refused()
        index.write_text(index_text.replace("aa/fixture","../escape"),encoding="utf-8")
        refused()
        index.write_text(index_text,encoding="utf-8")
        resource.unlink()
        refused()
        resource.write_bytes(b"synthetic resource")
        check()
    print("PASS: native selected-client provenance, archive SHA-256, bytecode MD5, resource index and path refusal")


def canonical_archive_fixture(binary):
    import hashlib
    import io
    import struct
    import zipfile
    import zlib
    raw = b"synthetic member only\n" * 100
    name = "example.pyj"
    raw_hash = hashlib.sha256(raw).hexdigest()
    slot = 4096
    with tempfile.TemporaryDirectory(prefix="native canonical archive ") as tmp:
        path = Path(tmp) / "fixture.ccp"
        def build(level):
            compressed = zlib.compress(raw, level)
            stream = io.BytesIO()
            with zipfile.ZipFile(stream, "w", compression=zipfile.ZIP_STORED) as archive:
                archive.writestr(name, compressed + b"\0" * (slot-len(compressed)))
            data = bytearray(stream.getvalue())
            cd = data.index(b"PK\x01\x02")
            body = 30 + len(name)
            crc = zlib.crc32(compressed)
            struct.pack_into("<III", data, 14, crc, len(compressed), len(compressed))
            struct.pack_into("<III", data, cd+16, crc, len(compressed), len(compressed))
            canonical = bytearray(data)
            canonical[14:26] = b"\0"*12
            canonical[cd+16:cd+28] = b"\0"*12
            canonical[body:body+slot] = b"\0"*slot
            expected = hashlib.sha256(canonical + bytes.fromhex(raw_hash)).hexdigest()
            return data, expected, body, len(compressed)
        expected = None
        for level in (1, 9):
            data, checksum, body, length = build(level)
            if expected is not None and expected != checksum:
                raise ValueError("Synthetic canonical fixture differs by compression level")
            expected = checksum
            path.write_bytes(data)
            launcher.native_command("archive-fixture", path, name, slot, raw_hash, expected, binary=binary)
            for offset in (body, body+length, 14, 10):
                mutated = bytearray(data)
                mutated[offset] ^= 1
                path.write_bytes(mutated)
                result = subprocess.run([str(binary), "archive-fixture", str(path), name, str(slot), raw_hash, expected],
                                        capture_output=True, timeout=10)
                if result.returncode == 0:
                    raise ValueError("Native canonical archive accepted mutation")
        # Production pins must never accept stock, unknown, missing or synthetic files.
        result = subprocess.run([str(binary), "client-verify", str(launcher.ROOT), str(Path(tmp))],
                                capture_output=True, timeout=10)
        if result.returncode == 0:
            raise ValueError("Native client verifier accepted unpinned folder")
    print("PASS: canonical archive compression parity, CRC/padding/header/hash refusal and pinned-client gate")


def client_settings_fixture(binary):
    import json
    with tempfile.TemporaryDirectory(prefix="native client settings ") as tmp:
        root=Path(tmp)
        profile=root / "profile"
        settings=profile / "settings"
        settings.mkdir(parents=True)
        prefs=settings / "prefs.ini"
        good=b"# synthetic\r\nbreakpadUpload=0\r\nsentry_io_dsn=http://0@127.0.0.1:9/0\r\nchatserver_disable_tls=1"
        prefs.write_bytes(good)
        stamp=prefs.stat().st_mtime_ns
        launcher.native_command("prefs-profile-verify-fixture", profile, binary=binary)
        if prefs.read_bytes()!=good or prefs.stat().st_mtime_ns!=stamp:
            raise ValueError("Native preference verification wrote data")
        def refused(command, *args):
            result=subprocess.run([str(binary),command,*map(str,args)],capture_output=True,timeout=10)
            if result.returncode==0:
                raise ValueError("Native settings fixture accepted invalid input")
        for bad in (good+b"\r\nbreakpadUpload=0", good+b"\r\nGOPYCHARM=x", good.replace(b"chatserver_disable_tls=1",b"chatserver_disable_tls=0"), b""):
            prefs.write_bytes(bad)
            refused("prefs-profile-verify-fixture",profile)
        prefs.write_bytes(good)
        second=profile/"settings_2"
        second.mkdir()
        (second/"prefs.ini").write_bytes(b"breakpadUpload=1")
        refused("prefs-profile-verify-fixture",profile)
        (second/"prefs.ini").write_bytes(good)
        launcher.native_command("prefs-profile-verify-fixture",profile,binary=binary)
        launcher.native_command("cache-path-verify-fixture",root,root,binary=binary)
        refused("cache-path-verify-fixture",root,profile)
        refused("cache-path-verify-fixture",root,"relative")
        if sys.platform=="win32":
            client=root/"tq-offline"
            expected=client.drive[0].lower()+"_"+"_".join(client.parts[1:]).lower().replace(" ","_").replace(":","")+"_127.0.0.1"
            actual=launcher.native_command("prefs-profile-name-fixture",client,binary=binary).stdout.decode().strip()
            if actual!=expected:
                raise ValueError("Native Windows settings profile naming differs from legacy convention")
        refused("client-launch-verify",launcher.ROOT,root)
    print("PASS: native preferences, read-only check, cache path match, profile name and launch refusal")


def maintenance_refusal_fixture(binary):
    with tempfile.TemporaryDirectory(prefix="native maintenance ") as tmp:
        root=Path(tmp)
        client=root/"tq-offline"
        client.mkdir()
        sentinel=client/"unrelated.txt"
        sentinel.write_bytes(b"untouched")
        for command, args in [
            ("client-maintenance-plan", (launcher.ROOT, client)),
            ("client-restore-files", (launcher.ROOT, client, "no")),
            ("client-restore-files", (launcher.ROOT, client, "confirm-closed-and-copy-write")),
        ]:
            result=subprocess.run([str(binary),command,*map(str,args)],capture_output=True,timeout=15)
            if result.returncode==0:
                raise ValueError("Native maintenance accepted unpinned or unconfirmed client")
        if sentinel.read_bytes()!=b"untouched" or list(client.iterdir())!=[sentinel]:
            raise ValueError("Native maintenance refusal modified fixture")
    print("PASS: native maintenance refuses invalid client and missing consent")


def bytecode_extraction_fixture(binary):
    import zipfile
    import zlib
    import warnings
    import stat
    with tempfile.TemporaryDirectory(prefix="native bytecode ") as tmp:
        root=Path(tmp)
        archive=root/"fixture.ccp"
        stage=root/"stage"
        stage.mkdir()
        with warnings.catch_warnings():
            warnings.simplefilter("ignore", UserWarning)
            with zipfile.ZipFile(archive,"w",compression=zipfile.ZIP_STORED) as z:
                for name,data in (("A.pyj",b"first"),("a.pyj",b"last"),("folder/B.pyj",b"other")):
                    z.writestr(name,zlib.compress(data))
        result=launcher.native_command("bytecode-unpack-fixture",archive,stage,binary=binary)
        if result.stdout.strip()!=b"2" or (stage/"a.pyc").read_bytes()!=b"last" or (stage/"folder/B.pyc").read_bytes()!=b"other":
            raise ValueError("Native archive duplicate/extraction parity failed")
        def refused(records,label):
            fresh=root/label
            fresh.mkdir()
            with zipfile.ZipFile(archive,"w",compression=zipfile.ZIP_STORED) as z:
                for name,raw in records:
                    z.writestr(name,raw)
            result=subprocess.run([str(binary),"bytecode-unpack-fixture",str(archive),str(fresh)],
                                  capture_output=True,timeout=15)
            if result.returncode==0:
                raise ValueError("Native extraction accepted invalid archive: "+label)
            return fresh
        payload=zlib.compress(b"synthetic")
        for i,name in enumerate(("../escape.pyj","CON.pyj","folder./x.pyj","a//b.pyj","C:/escape.pyj")):
            if list(refused([(name,payload)],f"bad{i}").iterdir()):
                raise ValueError("Unsafe inventory wrote files")
        if list(refused([("dir.pyj",payload),("DIR.pyc/file.pyj",payload)],"collision").iterdir()):
            raise ValueError("Collision inventory wrote files")
        link=zipfile.ZipInfo("linked.pyj")
        link.create_system=3
        link.external_attr=(stat.S_IFLNK|0o777)<<16
        if list(refused([(link,payload),("linked.pyj",payload)],"link").iterdir()):
            raise ValueError("Shadowed linked member wrote files")
        refused([("bad.pyj",payload[:-1])],"truncated")
        if (root/"escape.pyc").exists():
            raise ValueError("Archive escaped staging directory")
    print("PASS: native inert bytecode extraction, duplicate winner, path and link refusal, bounded invalid stream")


def native_prefs_transform_fixture(binary):
    import json
    spec = importlib.util.spec_from_file_location("patcher_fixture", launcher.ROOT / "tools/eve_patch.py")
    patcher = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(patcher)
    required = json.loads((launcher.ROOT / "tools/patches/3720952.json").read_text(encoding="utf-8"))["prefs"]["set"]
    for data in (b"", b"# fixture\r\nother=\xff\nbreakpadUpload=7\r\nlast=yes",
                 b"breakpadUpload=0\nsentry_io_dsn=wrong\nchatserver_disable_tls=0"):
        expected = data
        for key, value in required.items():
            if patcher.prefs_get(expected, key) != value:
                expected = patcher.prefs_set(expected, key, value)
        result = subprocess.run([str(binary), "client-prefs-transform"], input=data,
                                capture_output=True, timeout=15, check=True)
        if result.stdout != expected:
            raise ValueError("Native preference transform parity failed")
        again = subprocess.run([str(binary), "client-prefs-transform"], input=result.stdout,
                               capture_output=True, timeout=15, check=True)
        if again.stdout != result.stdout:
            raise ValueError("Native preference transform was not idempotent")
    for bad in (b"breakpadUpload=0\nbreakpadUpload=0", b"http=forbidden", b"x" * (4*1024*1024+1)):
        result = subprocess.run([str(binary), "client-prefs-transform"], input=bad,
                                capture_output=True, timeout=15)
        if result.returncode == 0 or result.stdout:
            raise ValueError("Native preference transform accepted invalid input")
    print("PASS: native preference byte parity, idempotence and refusal")


def main():
    binary = Path(sys.argv[1]).resolve(strict=True)
    stop = launcher.ROOT / "var/windows/marker with spaces.stop"
    private = launcher.ROOT / "private control 雪"
    diag = launcher.ROOT / "private diagnostics"
    cases = 0
    for signup, dev, control, diagnostics in itertools.product(
        (False, True), (False, True), (None, private), (None, diag)
    ):
        fields = (launcher.ROOT, stop, int(signup), int(dev),
                  control if control is not None else "",
                  diagnostics if diagnostics is not None else "")
        if dev and control is None:
            result = subprocess.run([str(binary), "server-plan", *map(str, fields)],
                                    capture_output=True, timeout=10)
            if result.returncode == 0 or result.stdout:
                raise ValueError("Native core accepted unsafe developer plan")
        else:
            expected = launcher.server_args(stop, signup, dev, control, diagnostics)
            launcher.native_core_plan("server-plan", fields, expected, binary=binary)
        cases += 1
    for dev in (False, True):
        expected = launcher.bot_args(private, stop, dev)
        launcher.native_core_plan("bot-plan", (launcher.ROOT, private, stop, int(dev)),
                                  expected, binary=binary)
        cases += 1
    print(f"PASS: {cases} native launcher policy cases (including refused plans)")
    supervisor_fixture(binary)
    portrait_fixture(binary)
    settings_fixture(binary)
    listener_fixture(binary)
    client_runtime_fixture(binary)
    native_http_fixture(binary)
    persistent_portrait_fixture(binary)
    integrated_session_fixture(binary)
    integrated_malformed_command_fixture(binary)
    shutdown_fixture(binary)
    bundle_integrity_fixture(binary)
    client_provenance_fixture(binary)
    canonical_archive_fixture(binary)
    client_settings_fixture(binary)
    native_prefs_transform_fixture(binary)
    maintenance_refusal_fixture(binary)
    bytecode_extraction_fixture(binary)
    if sys.platform == "win32":
        desktop_portrait_transport_fixture(binary)
        with tempfile.TemporaryDirectory() as tmp:
            result = subprocess.run([str(binary), "desktop-session", tmp, tmp, "1", "../bad"],
                                    input=b"", capture_output=True, timeout=10)
            if result.returncode == 0 or list(Path(tmp).iterdir()):
                raise ValueError("Invalid desktop session wrote runtime files")
            result = subprocess.run([str(binary), "desktop-session", tmp, tmp, "1", "0"*32, "invalid"],
                                    input=b"", capture_output=True, timeout=10)
            if result.returncode == 0 or list(Path(tmp).iterdir()):
                raise ValueError("Invalid desktop mode wrote runtime files")
        with tempfile.TemporaryDirectory() as tmp:
            result = subprocess.run([str(binary), "client-patch-plan", str(launcher.ROOT), tmp],
                                    capture_output=True, timeout=10)
            if result.returncode == 0 or list(Path(tmp).iterdir()):
                raise ValueError("Native patch plan accepted or changed an invalid client")
        for mode, verb, fields in (("solo","save",[]),("admin","spawn",["Miner","red","mine","3","role","Hulk"]),("admin","despawn",["all"]),("dev","spawn",["Miner","red","mine","1001","role","Hulk"])):
            result = subprocess.run([str(binary),"desktop-admin",str(launcher.ROOT),"0",mode,verb,*fields],capture_output=True,timeout=10)
            if result.returncode == 0 or result.stdout:
                raise ValueError("Desktop admin accepted an invalid action")
        for cmd in ("client-prefs-apply", "client-prefs-restore", "client-apply-files", "client-cache-apply", "client-cache-restore"):
            with tempfile.TemporaryDirectory() as tmp:
                result = subprocess.run([str(binary),cmd,str(launcher.ROOT),tmp,"invalid-confirmation"],capture_output=True,timeout=10)
                if result.returncode == 0 or list(Path(tmp).iterdir()):
                    raise ValueError("Native mutation accepted invalid confirmation")
        import os
        shell = Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"
        subprocess.run([str(shell), "-NoLogo", "-NoProfile", "-NonInteractive", "-File",
                        str(launcher.ROOT / "tools/windows/native_cache_transaction.ps1"), "-Fixture"],
                       check=True, timeout=20)
        subprocess.run([str(shell), "-NoLogo", "-NoProfile", "-NonInteractive", "-File",
                        str(launcher.ROOT / "tools/windows/Measure-Runtime.ps1"), "-Fixture"],
                       check=True, timeout=25)
        subprocess.run([sys.executable, "-I", str(launcher.ROOT / "tools/windows/qualify_native.py"), "--self-test"], check=True, timeout=20)
        desktop = (launcher.ROOT / "tools/windows/native_desktop.ps1").read_text(encoding="utf-8")
        if desktop.count("$timer.Add_Tick(") != 1 or desktop.count("$form.Add_FormClosing(") != 1:
            raise ValueError("Duplicate desktop event handlers")
        subprocess.run([str(binary), "desktop-gui-smoke", str(launcher.ROOT)], cwd=launcher.ROOT, check=True, timeout=40)
        subprocess.run([sys.executable, "-I", str(launcher.ROOT / "tools/windows/launcher.py"), "--ui-smoke"],
                       cwd=launcher.ROOT, check=True, timeout=30)
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
