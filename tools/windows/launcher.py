#!/usr/bin/env python3
"""Experimental Windows local-play launcher. No patching or stored credentials."""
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
HOST = "127.0.0.1"
PORT = 26000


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


def client_copy(path, root=ROOT):
    client = Path(path).resolve(strict=True)
    if client.name.casefold() != "tq-offline":
        raise ValueError("Select a separate client folder named tq-offline, not the live install.")
    if not (client / "bin64/exefile.exe").is_file():
        raise ValueError("Client executable missing.")
    if not (client.parent / "ResFiles").is_dir():
        raise ValueError("Complete sibling ResFiles directory required.")
    ini = (client / "start.ini").read_text(encoding="utf-8-sig")
    builds = re.findall(r"(?im)^\s*build\s*=\s*(\d+)\s*$", ini)
    if builds != [pinned_build(root)]:
        raise ValueError("This launcher currently accepts only the pinned build.")
    return client


def server_args(stopfile, signup):
    return [str(BIN / "eve-offline-server.exe"),
            "--world", str(WORLD), "--content", str(BUNDLE),
            "--authored", str(ROOT / "content"), "--world-accounts", "--chat",
            "--gateway", "--gateway-addr", HOST,
            "--bind", f"{HOST}:{PORT},signup={'on' if signup else 'off'}",
            "--stop-file", str(stopfile)]


def verify_bundle():
    # Import the existing verifier, keeping tools/ behind the standard library.
    sys.path.append(str(ROOT / "tools"))
    import content
    single, files = content.read_manifest(str(BUNDLE))
    if (single.get("client_build") != pinned_build()
            or single.get("systems") != "all" or not files
            or single.get("extractor") != content.extractor_hash()):
        raise ValueError("Missing, partial or stale pinned content bundle; re-extract first.")
    if content.check_manifest(str(BUNDLE)):
        raise ValueError("Content manifest verification failed; re-extract and run --check.")


def prepare_launch(path):
    client = client_copy(path)
    patcher = [sys.executable, "-I", str(ROOT / "tools/eve_patch.py")]
    flags = ["--client", str(client), "--server", HOST]
    # Read-only. Applying or reverting the patch is always the operator's job.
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


def client_args(client, block, token):
    # Only fixed manifest flags and the documented local server/login options.
    return [str(client / "bin64/exefile.exe"), "/server:" + HOST,
            "/ssoToken=" + token, *block["args"]]


def reachable():
    try:
        with socket.create_connection((HOST, PORT), timeout=0.15):
            return True
    except OSError:
        return False


def probe_server():
    """Use the server's VersionExchange probe, not just an open TCP port."""
    try:
        result = subprocess.run([str(BIN / "eve-offline-server.exe"),
                                 "--probe", f"{HOST}:{PORT}"], cwd=ROOT,
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                timeout=4, creationflags=subprocess.CREATE_NO_WINDOW)
        return result.returncode == 0
    except (OSError, subprocess.TimeoutExpired):
        return False


def main():
    if os.name != "nt":
        sys.exit("This launcher is for Windows 11.")
    import tkinter as tk
    from tkinter import filedialog, messagebox, ttk

    window = tk.Tk()
    window.title("Space Offline | Windows 11 preview")
    window.geometry("680x405")
    window.minsize(640, 390)
    frame = ttk.Frame(window, padding=18)
    frame.pack(fill="both", expand=True)
    frame.columnconfigure(0, weight=1)
    path = tk.StringVar()
    user = tk.StringVar()
    password = tk.StringVar()
    signup = tk.BooleanVar(value=False)
    isolated = tk.BooleanVar(value=False)
    status = tk.StringVar(value="Server stopped. Prepare content and client first.")
    server = None
    client = None
    stopfile = None
    ready = False
    busy = False
    stopping = 0.0
    started = 0.0
    next_probe = 0.0
    results = queue.Queue()

    ttk.Label(frame, text="Space Offline", font=("Segoe UI", 20, "bold")).grid(sticky="w")
    ttk.Label(frame, text="Native Windows preview • local play only • 127.0.0.1:26000").grid(sticky="w")
    ttk.Label(frame, text="Separate offline client directory").grid(sticky="w", pady=(12, 0))
    paths = ttk.Frame(frame)
    paths.grid(sticky="ew")
    paths.columnconfigure(0, weight=1)
    ttk.Entry(paths, textvariable=path).grid(row=0, column=0, sticky="ew")
    def browse():
        selected = filedialog.askdirectory()
        if selected:
            path.set(selected)
    ttk.Button(paths, text="Browse", command=browse).grid(row=0, column=1, padx=(6, 0))
    fields = ttk.Frame(frame)
    fields.grid(sticky="ew", pady=8)
    fields.columnconfigure((0, 1), weight=1)
    ttk.Label(fields, text="Local account").grid(row=0, column=0, sticky="w")
    ttk.Label(fields, text="Password (not saved)").grid(row=0, column=1, sticky="w")
    ttk.Entry(fields, textvariable=user).grid(row=1, column=0, sticky="ew", padx=(0, 5))
    ttk.Entry(fields, textvariable=password, show="*").grid(row=1, column=1, sticky="ew")
    ttk.Checkbutton(frame, text="Allow new local accounts for this server run",
                    variable=signup).grid(sticky="w")
    ttk.Checkbutton(frame, text="I disconnected all external networking (including VPNs).",
                    variable=isolated).grid(sticky="w", pady=(6, 0))
    ttk.Label(frame, text="No Windows jail yet. Client flags alone do not prevent egress.",
              wraplength=600).grid(sticky="w")
    buttons = ttk.Frame(frame)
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

    def start_done(_):
        nonlocal server, stopfile, ready, started, stopping, next_probe
        if reachable():
            raise ValueError("Local game port is already occupied.")
        WORLD.parent.mkdir(parents=True, exist_ok=True)
        logdir = ROOT / "logs/windows"
        logdir.mkdir(parents=True, exist_ok=True)
        runid = uuid.uuid4().hex
        stopfile = WORLD.parent / ("launcher-" + runid + ".stop")
        with (logdir / ("server-" + runid + ".log")).open("xb") as log:
            server = subprocess.Popen(server_args(stopfile, signup.get()),
                                      cwd=ROOT, stdout=log, stderr=subprocess.STDOUT,
                                      creationflags=subprocess.CREATE_NO_WINDOW)
        ready = False
        stopping = 0.0
        started = time.monotonic()
        next_probe = started
        status.set("Server starting; waiting for game protocol greeting...")

    def start():
        if busy or server is not None:
            return
        if not (BIN / "eve-offline-server.exe").is_file():
            messagebox.showerror("Build required", "Run tools/windows/build.py first.")
            return
        status.set("Verifying content bundle...")
        work(verify_bundle, start_done)

    def stop():
        nonlocal stopping
        if server is None or not ready or stopping or client is not None or busy:
            return
        try:
            stopfile.touch(exist_ok=False)
            stopping = time.monotonic()
            status.set("Saving and stopping server; do not force-close.")
        except OSError:
            messagebox.showerror("Stop failed", "Could not write the stop file. Server left running.")

    def play():
        if busy or not ready or server is None or client is not None or stopping:
            return
        if not isolated.get():
            messagebox.showerror("Isolation required", "Disconnect external networking before launching.")
            return
        try:
            token = login_token(user.get(), password.get())
        except ValueError as exc:
            messagebox.showerror("Account", str(exc))
            return
        password.set("")
        selected = path.get()
        def launch_done(result):
            nonlocal client
            if not isolated.get() or not ready or server is None or stopping:
                raise ValueError("Server or isolation confirmation changed; launch cancelled.")
            clientdir, block = result
            env = os.environ.copy()
            env.update(block["env"])
            try:
                client = subprocess.Popen(client_args(clientdir, block, token),
                                          cwd=clientdir, env=env)
            except OSError:
                # Never display a command line containing credentials.
                raise ValueError("Client could not start.") from None
            status.set("Client started. Protocol greeting does not prove login or gameplay.")
        status.set("Verifying offline client and resources...")
        work(lambda: prepare_launch(selected), launch_done)

    start_button = ttk.Button(buttons, text="Start server", command=start)
    stop_button = ttk.Button(buttons, text="Stop server", command=stop)
    play_button = ttk.Button(buttons, text="Play client", command=play)
    for widget in (start_button, stop_button, play_button):
        widget.pack(side="left", padx=(0, 8))
    ttk.Label(frame, textvariable=status, wraplength=610).grid(sticky="ew")

    def probe_done(ok):
        nonlocal ready
        if server is not None and server.poll() is None and not stopping and ok:
            ready = True
            status.set("Local server returned the expected game protocol greeting.")

    def refresh():
        nonlocal server, client, ready, busy, stopping, stopfile, next_probe
        if client is not None and client.poll() is not None:
            client = None
            status.set("Client exited.")
        if server is not None:
            code = server.poll()
            if code is not None:
                server = None
                ready = False
                stopping = 0.0
                if stopfile is not None:
                    stopfile.unlink(missing_ok=True)
                status.set(f"Server exited ({code}). Logs: logs/windows")
            elif stopping and time.monotonic() - stopping > 30:
                status.set("Server still saving/stopping. No forced termination performed.")
            elif not stopping and not ready:
                if time.monotonic() - started > 120:
                    status.set("Server greeting not received. Check logs/windows; no force-stop performed.")
                if not busy and time.monotonic() >= next_probe:
                    next_probe = time.monotonic() + 2
                    work(probe_server, probe_done)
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
        start_button.configure(state="normal" if server is None and not busy and client is None else "disabled")
        stop_button.configure(state="normal" if server is not None and ready and not stopping and not busy and client is None else "disabled")
        play_button.configure(state="normal" if ready and not stopping and not busy and client is None else "disabled")
        window.after(500, refresh)

    def close():
        if busy or client is not None or server is not None:
            messagebox.showinfo("Close", "Close the client, stop the server cleanly, then close the launcher.")
        else:
            window.destroy()
    window.protocol("WM_DELETE_WINDOW", close)
    refresh()
    window.mainloop()


if __name__ == "__main__":
    main()
