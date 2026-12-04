"""Operator-run setup for a personally owned, separate pinned offline client."""
import argparse
import importlib.util
import os
from pathlib import Path
import subprocess
import sys

SPEC = importlib.util.spec_from_file_location("windows_launcher", Path(__file__).with_name("launcher.py"))
launcher = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(launcher)


def preflight(selected, confirmed):
    if not confirmed:
        raise ValueError("Close all client/helpers/servers and disconnect external networking first")
    if not selected.strip():
        raise ValueError("Select your separate tq-offline client folder")
    client = launcher.client_copy(selected)
    if client.is_relative_to(launcher.ROOT.resolve()):
        raise ValueError("Keep your personal client outside the project directory")
    for name in ("code.ccp", "resfileindex.txt"):
        if not (client / name).is_file():
            raise ValueError("Missing local client file: " + name)
    launcher.isolation.check()
    if any(launcher.reachable(port) for port in (26000, 5222, 8443, 8090)):
        raise ValueError("Stop every local game server before preparation")
    return client


def patch_command(client, action):
    if action not in ("plan", "apply", "verify", "revert"):
        raise ValueError("Unknown client preparation action")
    return [sys.executable, "-I", str(launcher.ROOT / "tools/eve_patch.py"),
            action, "--client", str(client), "--server", "127.0.0.1"]


def run_action(selected, action, confirmed, write_confirmed=False):
    if action not in ("plan", "prepare", "verify", "restore"):
        raise ValueError("Unknown setup action")
    if action in ("prepare", "restore") and not write_confirmed:
        raise ValueError("Explicit permission to modify this separate client copy is required")
    client = preflight(selected, confirmed)

    def run(command):
        launcher.isolation.check()
        subprocess.run(command, cwd=launcher.ROOT, check=True)

    if action == "plan":
        run(patch_command(client, "plan"))
    elif action == "prepare":
        run(patch_command(client, "plan"))
        run(patch_command(client, "apply"))
        run(patch_command(client, "verify"))
        run(launcher.content_prepare_command(str(client), True))
        print("PASS: client and local content verified. Open Launch.cmd.")
    elif action == "verify":
        run(patch_command(client, "verify"))
        run(launcher.content_prepare_command(str(client), True) + ["--check-only"])
        print("PASS: client and existing local content verified.")
    else:
        run(patch_command(client, "revert"))
        print("Client restore finished. Prepare again before offline play.")
    launcher.isolation.check()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", nargs="?", choices=("plan", "prepare", "verify", "restore"))
    parser.add_argument("--client")
    parser.add_argument("--confirm-disconnected", action="store_true")
    parser.add_argument("--confirm-copy-write", action="store_true")
    args = parser.parse_args()
    if os.name != "nt":
        parser.error("Windows only")
    try:
        if args.action is None:
            print("Space Offline - Windows local client preparation")
            print("Use your own complete pinned client copy named tq-offline with sibling ResFiles.")
            print("Never select your live installation. Close all clients/helpers and servers.")
            client = input("Full tq-offline folder: ").strip().strip('"')
            confirmed = input("External networking physically disconnected and processes closed? Type YES: ") == "YES"
            print("1 Plan (read-only) | 2 Prepare and verify | 3 Verify | 4 Restore")
            action = {"1": "plan", "2": "prepare", "3": "verify", "4": "restore"}.get(input("Action: ").strip())
            if action is None:
                raise ValueError("No valid action selected")
            write_confirmed = False
            if action in ("prepare", "restore"):
                write_confirmed = input("Modify only this separate client copy using the existing backup-aware tool? Type YES: ") == "YES"
        else:
            client, action = args.client or "", args.action
            confirmed, write_confirmed = args.confirm_disconnected, args.confirm_copy_write
        run_action(client, action, confirmed, write_confirmed)
        return 0
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError, EOFError) as exc:
        print("Client preparation stopped:", exc, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
