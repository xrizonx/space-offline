# Windows 11 port (experimental)

This branch introduces native Windows x64 tooling; it is not yet a verified
Windows release. The server remains Rust and uses the existing offline
dependency policy. WSL/Docker is not needed for the proposed runtime, but
the existing build image supplies the exact audited dependency bytes.

## Manual build

Install Rust 1.93+ with the x86_64-pc-windows-msvc target, the MSVC C++ build
tools and Windows SDK, and Python 3.11+ (with tkinter for the future GUI).
These are operator actions. No automatic installers or CI are added.

Obtain the exact distro registry from a trusted copy of the existing build
image, built from containers/build.Dockerfile. From a machine with that image:

    docker create --name space-offline-registry eve-offline-build
    docker cp space-offline-registry:/usr/share/cargo/registry ./registry
    docker rm space-offline-registry

Copy the registry directory itself to out/windows-registry on Windows, or
point the build script at it. Do not substitute crates.io versions: the
distro Cargo.lock uses placeholder checksums and patched manifests.
The script checks the allowlist, tree digests and notices before Cargo runs,
and keeps the original Cargo configuration, lock and dependency files intact.
If the registry does not match, stop and acquire the matching registry.

From the repository root in PowerShell:

    py -3 -I tools/windows/build.py --jobs 4 --test

Output: out/windows-build/x86_64-pc-windows-msvc/release.
A build failure is a real blocker: do not use --unlocked or change hashes to
silence it. The existing Linux gate is still required before upstreaming.

## Content

Use only a personally installed, separate offline client copy with a supported
build and complete sibling ResFiles. The pinned build is currently 3720952
(see tools/builds.tsv; check the table before preparing a client).
No client files, extracted bundle or login credentials go into Git.

Native extraction is experimental. With a fully disconnected machine and
the client closed, the operator may run:

    py -3 -I tools/content.py --client 'D:\EVE-offline\tq-offline' --resfiles 'D:\EVE-offline\ResFiles' --out out/content
    py -3 -I tools/content.py --client 'D:\EVE-offline\tq-offline' --resfiles 'D:\EVE-offline\ResFiles' --out out/content --check

Windows intentionally leaves other PIDs' stale staging directories alone:
delete an abandoned out/content.tmp-* manually only after ensuring no
extractor is running. Never delete an active content directory or world.

## Validation

Run the native release build, workspace tests, Python tool tests, a
loopback server-only smoke test, clean stop-file shutdown/restart, content
verification and human client testing. The Linux jail does not exist on
Windows; application flags are not an egress boundary. Do not launch the
offline client on a connected machine without a validated isolation method.
See goal.md for remaining work.
