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

## Experimental GUI launcher

Run from the checkout (Python with tkinter):

    tools\windows\Launch.cmd

or:

    py -3 -I tools/windows/launcher.py

The operator must first create their own separate tq-offline copy with sibling
ResFiles and prepare that copy using the existing patcher guide. For local
play pass the server address to both patch commands:

    py -3 -I tools/eve_patch.py apply --client 'D:\EVE-offline\tq-offline' --server 127.0.0.1
    py -3 -I tools/eve_patch.py verify --client 'D:\EVE-offline\tq-offline' --server 127.0.0.1

Do not patch the live installation. Prepare the copy and extract content with
external networking disconnected. The GUI does not patch or copy client data.
It currently requires the exact pinned client build, a verified full bundle,
and human confirmation that all external networking is disconnected before
Play. This confirmation is not a technical isolation check; no Windows jail
has been implemented. Do not reconnect until the client and its helpers exit.
Use a trusted server only. The upstream server can execute client code.

Start server checks the manifest and starts a loopback-only account world at
var/windows/world.dat. It uses the existing chat and gateway flags and writes
one server log per run under logs/windows. Enable sign-up on the first run,
enter a local account name and password and choose Play once the game port is
ready. Close the client before Stop server, which uses the native server stop
file and waits without force-killing. The GUI refuses to close while its
processes remain active. Passwords are not written by the GUI; the existing
client protocol requires the token in its process arguments, visible to local
process inspection. Use a unique offline-only password. TCP readiness is not
proof of client login.

Source-level tests (invented data only):

    py -3 -I tools/windows/test_launcher.py
    py -3 -I tools/test_content.py
    py -3 -I tools/test_check_deps.py

Native build, runtime, client preparation, shutdown and isolation remain
unverified. LAN, additional clients, bot controls and packaging are deferred.
