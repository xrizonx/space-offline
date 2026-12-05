"""Operator-run setup for a personally owned, separate pinned offline client."""
import argparse
import importlib.util
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

SPEC = importlib.util.spec_from_file_location("windows_launcher", Path(__file__).with_name("launcher.py"))
launcher = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(launcher)
CACHE_SPEC = importlib.util.spec_from_file_location("native_cachefolder", Path(__file__).with_name("cachefolder.py"))
cachefolder = importlib.util.module_from_spec(CACHE_SPEC)
CACHE_SPEC.loader.exec_module(cachefolder)


def preflight(selected, confirmed):
    if not confirmed:
        raise ValueError("Close all client/helpers/servers before preparing")
    if not selected.strip():
        raise ValueError("Select your separate tq-offline client folder")
    client = launcher.client_copy(selected)
    if client.is_relative_to(launcher.ROOT.resolve()):
        raise ValueError("Keep your personal client outside the project directory")
    for name in ("code.ccp", "resfileindex.txt"):
        if not (client / name).is_file():
            raise ValueError("Missing local client file: " + name)
    print("Preflight: validating local client files and checking local server ports", flush=True)
    if any(launcher.reachable(port) for port in (26000, 5222, 8443, 8090)):
        raise ValueError("Stop every local game server before preparation")
    return client


def verify_writable_copy(client):
    manifest_path = launcher.ROOT / "tools/patches" / (launcher.pinned_build() + ".json")
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    for rel in manifest["files"]:
        path = client / rel
        if not path.is_relative_to(client) or ".." in Path(rel).parts:
            raise ValueError("Invalid preparation manifest path")
        launcher.refuse_linked_path(path, single_link=True)
        for suffix in (".eveoffline-orig", ".eveoffline-tmp"):
            launcher.refuse_linked_path(path.with_name(path.name + suffix),
                                       single_link=True, allow_missing=True)


def inspect_start_ini(client, *, prepared=False):
    """Use the exact pinned manifest, not a build-number-only rewrite.

    Existing eve_patch.py applies the INI change and retains its verified
    original backup. This check gives the operator an actionable result.
    """
    manifest = json.loads((launcher.ROOT / "tools/patches" /
                           (launcher.pinned_build() + ".json")).read_text(encoding="utf-8"))
    entry = manifest["files"]["start.ini"]
    if entry["kind"] != "ini":
        raise ValueError("Unexpected pinned start.ini manifest entry")
    path = launcher.refuse_linked_path(client / "start.ini")
    digest = hashlib.sha256(path.read_bytes()).hexdigest()
    if digest == entry["sha256_patched"]:
        state = "prepared"
    elif digest == entry["sha256_stock"]:
        state = "stock"
    else:
        raise ValueError("start.ini matches neither the pinned stock nor prepared SHA-256. "
                         "Obtain the exact stock file for this build; do not edit the build number.")
    if prepared and state != "prepared":
        raise ValueError("start.ini did not reach the expected prepared hash")
    expected = ", ".join(f"{key}={value}" for key, value in entry["set"].items())
    print(f"start.ini: {state}; expected offline setting: {expected}", flush=True)
    return state


def patch_command(client, action):
    if action not in ("plan", "apply", "verify", "revert"):
        raise ValueError("Unknown client preparation action")
    return [sys.executable, "-I", str(launcher.ROOT / "tools/eve_patch.py"),
            action, "--client", str(client), "--server", "127.0.0.1"]


def native_maintenance(client, command, *args):
    print("Setup stage: native " + command, flush=True)
    try:
        result = launcher.native_command(command, launcher.ROOT, client, *args, timeout=320)
    except subprocess.CalledProcessError as exc:
        detail = (exc.stderr or b"").decode("utf-8", errors="replace").strip()
        raise ValueError("Native maintenance refused: " + (detail[-1000:] or command)) from None
    # No credentials are included in native maintenance output.
    print(result.stdout.decode("utf-8", errors="replace").rstrip(), flush=True)


def run_action(selected, action, confirmed, write_confirmed=False, cache_confirmed=False, *, native=False):
    if action not in ("plan", "prepare", "verify", "restore"):
        raise ValueError("Unknown setup action")
    if action in ("prepare", "restore") and not write_confirmed:
        raise ValueError("Explicit permission to modify this separate client copy is required")
    client = preflight(selected, confirmed)
    if action in ("prepare", "restore"):
        verify_writable_copy(client)

    def run(command):
        stage = ("content extraction / verification" if len(command) > 2 and
                 Path(command[2]).name == "prepare_content.py" else
                 command[3] if len(command) > 3 else "content")
        print("Setup stage:", stage, flush=True)
        try:
            subprocess.run(command, cwd=launcher.ROOT, check=True)
        except subprocess.CalledProcessError:
            print("Stopped during setup stage:", stage, file=sys.stderr)
            raise

    if action in ("plan", "prepare", "verify"):
        inspect_start_ini(client, prepared=action == "verify")
    if native and action in ("plan", "prepare", "restore"):
        native_maintenance(client, "client-maintenance-plan")
    if native and action in ("plan", "prepare"):
        native_maintenance(client, "client-settings-plan")
    if action == "plan":
        run(patch_command(client, "plan"))
        _, lines = cachefolder.check(client)
        for line in lines:
            print(line, flush=True)
    elif action == "prepare":
        print("Setup stage: checking bundled native content dependencies", flush=True)
        subprocess.run([sys.executable, "-I", str(launcher.ROOT / "tools/windows/content_dependencies.py"), "--probe"],
                       cwd=launcher.ROOT, check=True)
        run(patch_command(client, "plan"))
        print("Setup stage: native Windows resource cache", flush=True)
        cachefolder.configure(client, cache_confirmed)
        # apply already runs full do_verify, even when no writes are required.
        # Avoid scanning the entire resource cache a second time.
        apply = patch_command(client, "apply")
        if native:
            apply.append("--native-prefs")
        run(apply)
        inspect_start_ini(client, prepared=True)
        if native:
            native_maintenance(client, "client-settings-verify")
        command = launcher.content_prepare_command(str(client), True, native=True) if native else launcher.content_prepare_command(str(client), True)
        run(command)
        if native:
            launcher.verify_native_bundle(client=client)
        print("PASS: client and local content verified. Open Launch.cmd.")
    elif action == "verify":
        if native:
            launcher.prepare_launch(str(client), native=True)
            # Preserve the full legacy semantic check and its recovery of a
            # pending preparation marker BEFORE the native gate rejects it.
            run(launcher.content_prepare_command(str(client), True) + ["--check-only"])
            launcher.verify_native_bundle(client=client)
        else:
            run(patch_command(client, "verify"))
            run(launcher.content_prepare_command(str(client), True) + ["--check-only"])
        print("PASS: client and existing local content verified.")
    else:
        if native:
            native_maintenance(client, "client-restore-files", "confirm-closed-and-copy-write")
        # The existing revert validates that every target is now stock and
        # restores only recorded preferences whose values remain ours.
        run(patch_command(client, "revert"))
        cachefolder.restore(client, cache_confirmed)
        print("Client restore finished. Prepare again before offline play.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", nargs="?", choices=("plan", "prepare", "verify", "restore"))
    parser.add_argument("--client")
    parser.add_argument("--confirm-closed", "--confirm-disconnected", dest="confirm_closed", action="store_true",
                        help="confirm all client, helper and server processes are closed (legacy flag accepted)")
    parser.add_argument("--confirm-copy-write", action="store_true")
    parser.add_argument("--confirm-cache-write", action="store_true",
                        help="allow changing/restoring the shared current-user CACHEFOLDER registry value")
    parser.add_argument("--native-maintenance", action="store_true",
                        help="use the optional Rust plan, verify and original-file restore")
    args = parser.parse_args()
    if os.name != "nt":
        parser.error("Windows only")
    try:
        if args.action is None:
            print("Space Offline - Windows local client preparation")
            print("Use your own complete pinned client copy named tq-offline with sibling ResFiles.")
            print("Never select your live installation. Close all clients/helpers and servers.")
            client = input("Full tq-offline folder: ").strip().strip('"')
            confirmed = input("All client, helper and server processes closed? Type YES: ") == "YES"
            print("1 Plan (read-only) | 2 Prepare and verify | 3 Verify | 4 Restore")
            action = {"1": "plan", "2": "prepare", "3": "verify", "4": "restore"}.get(input("Action: ").strip())
            if action is None:
                raise ValueError("No valid action selected")
            write_confirmed = False
            cache_confirmed = False
            if action in ("prepare", "restore"):
                write_confirmed = input("Modify only this separate client copy using the existing backup-aware tool? Type YES: ") == "YES"
                if write_confirmed:
                    print("CACHEFOLDER is shared by EVE clients for this Windows user. "
                          "The previous value is backed up; Restore can put it back.")
                    cache_confirmed = input("Allow configuring/restoring the shared cache registry value? Type YES: ") == "YES"
        else:
            client, action = args.client or "", args.action
            confirmed, write_confirmed = args.confirm_closed, args.confirm_copy_write
            cache_confirmed = args.confirm_cache_write
        run_action(client, action, confirmed, write_confirmed, cache_confirmed, native=args.native_maintenance)
        return 0
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError, EOFError) as exc:
        print("Client preparation stopped:", exc, file=sys.stderr)
        print("Review the stage above. Keep .eveoffline-orig backups and existing saves. "
              "Use Plan/Verify, or Restore explicitly if necessary.", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
