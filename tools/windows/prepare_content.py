#!/usr/bin/env python3
"""Operator-only full pinned content extraction/check; never patches or launches a client."""
import argparse
import importlib.util
import os
from pathlib import Path
import subprocess
import sys
import tempfile

SPEC = importlib.util.spec_from_file_location("windows_launcher", Path(__file__).with_name("launcher.py"))
launcher = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(launcher)
BYTECODE_SPEC = importlib.util.spec_from_file_location("windows_bytecode", Path(__file__).with_name("prepare_bytecode.py"))
bytecode = importlib.util.module_from_spec(BYTECODE_SPEC)
BYTECODE_SPEC.loader.exec_module(bytecode)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--client", type=Path, required=True)
    parser.add_argument("--check-only", action="store_true")
    parser.add_argument("--confirm-disconnected", action="store_true",
                        help="confirm all external networking is physically disconnected and all clients/helpers/servers are closed")
    args = parser.parse_args()
    if os.name != "nt":
        parser.error("this entry point is for Windows")
    if not args.confirm_disconnected:
        parser.error("disconnect external networking and close all server/client processes first")
    try:
        launcher.isolation.check()
        client = launcher.client_copy(args.client)
        if not (client / "resfileindex.txt").is_file():
            raise ValueError("Client resource index missing")
        if any(launcher.reachable(port) for port in (26000, 5222, 8443, 8090)):
            raise ValueError("Local server-related port occupied; close all server/client processes")
        command = [sys.executable, "-I", str(launcher.ROOT / "tools/content.py"),
                   "--client", str(client), "--resfiles", str(client.parent / "ResFiles"),
                   "--out", str(launcher.BUNDLE), "--build", launcher.pinned_build()]
        # Serialize the complete preparation (bytecode + content + checks).
        content = launcher.content_module()
        out = launcher.ROOT / "out"
        out.mkdir(parents=True, exist_ok=True)
        with content._windows_extract_lock(str(out / "windows-prepare")):
            if not args.check_only:
                archive = client / "code.ccp"
                if not archive.is_file():
                    raise ValueError("code.ccp is missing from the selected client copy")
                dest = out / "pyc"
                if dest.is_symlink() or (dest.exists() and
                        getattr(dest.lstat(), "st_file_attributes", 0) & 0x400):
                    raise ValueError("Linked local bytecode destination refused")
                with tempfile.TemporaryDirectory(prefix=".pyc-stage-", dir=out) as tmp:
                    stage = Path(tmp) / "pyc"
                    stage.mkdir()
                    count = bytecode.unpack_archive(archive, stage)
                    launcher.isolation.check()
                    content.publish_bundle(str(stage), str(dest))
                print(f"PASS: {count} local bytecode members unpacked (never executed)", flush=True)
                subprocess.run(command, cwd=launcher.ROOT, check=True)
            launcher.verify_bundle()
            launcher.verify_bundle_sources(client)
            subprocess.run(command + ["--check"], cwd=launcher.ROOT, check=True)
        launcher.isolation.check()
        print("PASS: pinned local bundle and client-backed content checks")
        return 0
    except (OSError, ValueError, RuntimeError, subprocess.SubprocessError) as exc:
        print("Content preparation refused:", exc, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
