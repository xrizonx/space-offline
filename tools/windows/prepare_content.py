#!/usr/bin/env python3
"""Operator-only full pinned content extraction/check; never patches or launches a client."""
import argparse
import importlib.util
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile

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
    parser.add_argument("--native-bytecode", action="store_true", help="use Rust inert archive extraction")
    parser.add_argument("--confirm-closed", "--confirm-disconnected", dest="confirm_closed", action="store_true",
                        help="confirm all client, helper and server processes are closed (legacy flag accepted)")
    args = parser.parse_args()
    if os.name != "nt":
        parser.error("this entry point is for Windows")
    if not args.confirm_closed:
        parser.error("close all server/client/helper processes first")
    try:
        client = launcher.client_copy(args.client)
        launcher.refuse_linked_path(client / "resfileindex.txt")
        if not (client / "resfileindex.txt").is_file():
            raise ValueError("Client resource index missing")
        if any(launcher.reachable(port) for port in (26000, 5222, 8443, 8090)):
            raise ValueError("Local server-related port occupied; close all server/client processes")
        runner = str(launcher.ROOT / "tools/windows/content_dependencies.py")
        print("Preflight: verifying native content dependencies", flush=True)
        subprocess.run([sys.executable, "-I", runner, "--probe"], cwd=launcher.ROOT, check=True)
        command = [sys.executable, "-I", runner,
                   "--client", str(client), "--resfiles", str(client.parent / "ResFiles"),
                   "--out", str(launcher.BUNDLE), "--build", launcher.pinned_build()]
        # Serialize the complete preparation (bytecode + content + checks).
        content = launcher.content_module()
        out = launcher.ROOT / "out"
        launcher.refuse_linked_path(out, allow_missing=True)
        out.mkdir(parents=True, exist_ok=True)
        pending = out / "content-preparation.pending"
        launcher.refuse_linked_path(pending, single_link=True, allow_missing=True)
        launcher.refuse_linked_path(out / "windows-prepare.extract.lock", single_link=True, allow_missing=True)
        launcher.refuse_linked_path(out / "content.extract.lock", single_link=True, allow_missing=True)
        launcher.refuse_linked_path(launcher.BUNDLE, allow_missing=True)
        with content._windows_extract_lock(str(out / "windows-prepare")):
            if not args.check_only:
                pending.write_text("Preparation incomplete; repeat preparation or full verification.\n", encoding="utf-8")
                archive = launcher.refuse_linked_path(client / "code.ccp")
                if not archive.is_file():
                    raise ValueError("code.ccp is missing from the selected client copy")
                dest = out / "pyc"
                if dest.is_symlink() or (dest.exists() and
                        getattr(dest.lstat(), "st_file_attributes", 0) & 0x400):
                    raise ValueError("Linked local bytecode destination refused")
                print("Stage 1/3: unpacking local code.ccp", flush=True)
                provenance = out / "pyc-source.sha256"
                launcher.refuse_linked_path(provenance, single_link=True, allow_missing=True)
                before = launcher.bundle_validation.digest(archive, "sha256")
                with tempfile.TemporaryDirectory(prefix=".pyc-stage-", dir=out) as tmp:
                    stage = Path(tmp) / "pyc"
                    stage.mkdir()
                    if args.native_bytecode:
                        binary = launcher.BIN / "eve-launcher.exe"
                        launcher.refuse_linked_path(binary)
                        result = subprocess.run([str(binary), "bytecode-unpack", str(launcher.ROOT),
                                                 str(client), str(stage)], cwd=launcher.ROOT,
                                                stdout=subprocess.PIPE, check=True, timeout=600)
                        count = int(result.stdout.decode("ascii").strip())
                        if not 1 <= count <= bytecode.MAX_FILES:
                            raise ValueError("Invalid native bytecode extraction count")
                    else:
                        count = bytecode.unpack_archive(archive, stage)
                    if launcher.bundle_validation.digest(archive, "sha256") != before:
                        raise ValueError("Client archive changed while extracting; close the client and retry")
                    content.publish_bundle(str(stage), str(dest))
                with tempfile.NamedTemporaryFile(mode="w", encoding="ascii", dir=out,
                                                 prefix=".pyc-source-", delete=False) as stream:
                    receipt_tmp = Path(stream.name)
                    stream.write(before + "\n")
                try:
                    receipt_tmp.replace(provenance)
                finally:
                    receipt_tmp.unlink(missing_ok=True)
                print(f"PASS: {count} local bytecode members unpacked (never executed)", flush=True)
                print("Stage 2/3: extracting full content bundle", flush=True)
                subprocess.run(command, cwd=launcher.ROOT, check=True)
            print("Stage 3/3: verifying local bundle and source provenance", flush=True)
            launcher.verify_bundle(allow_preparing=True)
            launcher.verify_bundle_sources(client, allow_preparing=True)
            subprocess.run(command + ["--check"], cwd=launcher.ROOT, check=True)
            pending.unlink(missing_ok=True)
        print("PASS: pinned local bundle and client-backed content checks")
        return 0
    except (OSError, ValueError, RuntimeError, zipfile.BadZipFile, subprocess.SubprocessError) as exc:
        print("Content preparation refused:", exc, file=sys.stderr)
        print("If preparation was interrupted, keep saves and backups; retry full preparation. "
              "The launcher will refuse incomplete content.", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
