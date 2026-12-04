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

Native extraction is experimental. With the client closed, regardless of adapter state, the operator may run:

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

Do not patch the live installation. The GUI does not patch or copy client data.
Preparation is independent of host adapters and WAN availability. Play requires
the exact pinned client, verified full bundle and ownership of the local game
listener. The launcher rechecks that listener while its client runs. No Windows
jail has been implemented; connected-host play is not egress containment.
Use a trusted server only. The upstream server can execute client code.

Start server checks the manifest and starts a loopback-only account world at
var/windows/world.dat. It uses the existing chat and gateway flags and writes
one server log per run under logs/windows. Enable sign-up on the first run,
enter a local account name and password and choose Play once the game port is
ready. Close the client before Stop server, which uses the native server stop
file and waits without force-killing. The GUI refuses to close while its
processes remain active. Passwords are not written by the GUI; the existing
client protocol requires the token in its process arguments, visible to local
process inspection. Use a unique offline-only password. Protocol greeting
readiness is not proof of client login.

Source-level tests (invented data only):

    py -3 -I tools/windows/test_launcher.py
    py -3 -I tools/test_content.py
    py -3 -I tools/test_check_deps.py

Native build, runtime, client preparation, shutdown and isolation remain
unverified. LAN, additional clients, bot controls and packaging are deferred.

## Windows persistence and privileged control (M2)

World files still use the existing Rust File::try_lock and atomic snapshot
format. Windows now retries sharing/lock violations on snapshot rename for
up to 250 ms. It never deletes the last good snapshot to work around a
locked destination. If the save still fails, the existing error path logs
it and leaves the old file and staged snapshot; close the conflicting
reader and retry. Directory fsync remains best effort.

Initially, the Unix control token and admin token routines used Unix permissions APIs
unconditionally. The first port revision refused disk-backed control tokens rather
than writing a credential with unverified permissions. Normal Windows
worlds do not create the implicit bot-control link. Explicit --bot-control
and --admin were disabled in that revision. See the private-control follow-up
below for the new experimental Windows opt-in; native validation is still required. Linux retains its current behavior. The DNS query log
also still needs Linux /proc privilege checks; it is not a Windows jail.

The new Windows-specific regression covers a locked snapshot destination,
preservation of the old world, and a subsequent successful replacement.
Native tests remain to be run. No new crates, unsafe code, or CI workflows.

## Manual lifecycle smoke test

After the native build, run:

    py -3 -I tools/windows/smoke.py

Or build, test and smoke in one manual command:

    py -3 -I tools/windows/build.py --jobs 4 --test --smoke

The test creates a unique disposable world and logs under out/windows-smoke,
uses loopback and an ephemeral port, requires a successful --probe greeting,
checks the world lock by attempting an offline edit, requests a clean stop,
checks shutdown and save evidence, and starts/stops the same test world a
second time. No live world, client or account is used. For a prepared,
verified content bundle, add --content out/content to smoke.py. Keep the
run directory for failure diagnosis. This is not a gameplay or isolation test.

The launcher now uses the protocol greeting probe rather than TCP acceptance
as its readiness gate. It cannot stop via the stop file before readiness,
because the server clears stale stop files at startup. If startup never
finishes, inspect the server log; the GUI will not force-kill a real world.

## Experimental private control directory (M2 follow-up)

The earlier blanket Windows refusal is replaced by an explicit opt-in. The
ordinary world directory is never used for credentials on Windows. Windows
PowerShell 5.1 is invoked with an embedded, noninteractive ACL helper; it
receives only an operation and a path, never a token. The helper requires
a local NTFS directory directly under LocalApplicationData named
SpaceOffline-Control or SpaceOffline-Control-<suffix>. It creates it with
a protected current-user-only DACL, refuses unfamiliar existing ACLs and
reparse points, checks the local profile parent, and verifies token files
before reading or writing. It does not repair insecure files. A separate
kernel lock prevents two server processes sharing one control directory.

For an experimental manual run (after native compilation and with a verified
bundle), in PowerShell:

    $control = Join-Path $env:LOCALAPPDATA 'SpaceOffline-Control-dev'
    $bin = 'out/windows-build/x86_64-pc-windows-msvc/release'
    & "$bin/eve-offline-server.exe" --dev --world var/windows/dev/world.dat --content out/content --world-accounts --bind 127.0.0.1:26000,signup=on --chat --gateway --gateway-addr 127.0.0.1 --bot-control $control --admin 127.0.0.1:8090

In a second terminal:

    $control = Join-Path $env:LOCALAPPDATA 'SpaceOffline-Control-dev'
    & 'out/windows-build/x86_64-pc-windows-msvc/release/eve-bots.exe' --connect 127.0.0.1:26000 --control $control --content out/content

The admin dashboard uses its existing admin.token and X-Admin-Token flow.
Do not publish tokens, expose the dashboard to LAN, or use an elevated
account. If an old control directory fails verification, leave it alone
and choose a new unused suffix. The manual --tokens path on Windows must
be an absolute path to bots.tsv in such a directory. The ACL helper does
not provision bot accounts. Normal gameplay remains available without the
optional flags. This mechanism assumes a trusted normal user profile; it
does not isolate against the same user, local administrators or a
compromised OS. Actual native security and integration tests are pending.

### Manual credential and control validation

The native workspace tests include positive creation, file verification,
exclusive lock checks and a negative test that adds an Everyone read ACE
to a synthetic token file and checks that the write is refused. No actual
credentials are used. The separate smoke runner starts a disposable dev
world, checks HTTP 401/200 authentication, verifies the bot control
HELLO/NO/OK exchange, attempts a competing server using the same control
directory, then stops and removes the disposable credential directory.
The smoke runner does not start the actual bot worker or prove gameplay.

    py -3 -I tools/windows/build.py --jobs 4 --test --smoke --smoke-controls

or after building:

    py -3 -I tools/windows/smoke_controls.py

Only run these on a normal non-elevated Windows account with a protected
local NTFS profile. Failure is a blocker; do not weaken ACLs to get a pass.

## Optional disconnected Windows host diagnostic

This optional read-only diagnostic is not invoked by preparation or Play. It uses built-in Windows PowerShell 5.1 networking
cmdlets, not Internet probes. Run on a physically disconnected PC or a
dedicated Windows VM with no network adapter attached:

    py -3 -I tools/windows/isolation.py

It requires both IPv4 and IPv6 loopback and rejects active or unknown
adapter/interface states, external default or gateway routes, unknown
interfaces and malformed or incomplete inventory. Disable or disconnect
all external physical and virtual networking yourself before the check;
do not run this over a remote desktop connection that would be lost.
The tool never disables an adapter, changes DNS, changes firewall policy,
requests elevation or contacts a live service. A pass is a snapshot only,
not a per-process network boundary. In particular it cannot exclude a
network reattachment, unknown OS channel, or helper process outside the
client directory. Keep the machine physically disconnected until all
client-related processes exit. A connected-host Windows jail remains
unimplemented and must not be inferred from this check.

### Launcher enforcement and remaining limits

Play checks the owned IPv4 local game listener before launching and periodically
while its client runs. Host adapter state, routes, IPv6 availability and WAN
connectivity are not prerequisites. An unavailable or foreign game listener
still blocks Play. If ownership is lost, the launcher requests termination only
of its own direct client, not unrelated helpers or the server. This is local
endpoint validation, not containment. No guarantee is made about external
traffic from the proprietary client or helpers.


## Simplified audited dependency preparation

The existing Linux build image is still the source of the approved crate
bytes. Export its registry as described above, then stage just the crates
in deps.allow:

    py -3 -I tools/windows/prepare_registry.py --source 'D:\export\registry'

The default destination is out/windows-registry. The tool rejects links,
reparse points and special files, copies only the allowlisted versions into
a temporary sibling directory, runs the existing digest/policy verifier,
and publishes the directory only on success. It refuses to overwrite an
existing registry. Use a trusted, private local staging parent, not a
shared or concurrently modified directory. It never fetches anything.

For an existing registry, check without copying:

    py -3 -I tools/windows/prepare_registry.py --check

Or prepare and build in one command (only when the destination is absent):

    py -3 -I tools/windows/build.py --registry-source 'D:\export\registry' --jobs 4 --test --smoke --smoke-controls

The distro-patched getrandom package's Windows target support remains
unverified. A matching digest proves the approved source bytes, not that
the crate compiles on MSVC. If Cargo reports a missing Windows dependency
or unsupported target, retain the full log for an owner-approved
dependency review. Do not edit the lockfile or bypass the digests.

## Content publication safety (Phase 5)

A Windows extraction holds a kernel byte-range writer lease beside the
output directory. Do not remove content.extract.lock: it is an empty,
reusable lock file, not evidence that a process is running. Windows releases
the held lease when the extractor exits or is killed. All Windows extractor
instances targeting the same output use this lease. Stop the server and
client before extracting; the lease serializes writers, not readers.
If a completed staging directory cannot be renamed into place, the driver
attempts to restore the previous bundle. If Windows also refuses rollback,
the previous bundle remains under content.old-<pid>; do not delete it.
Close conflicting readers, verify the backup with the manifest checker,
and recover it manually before attempting another extraction. A process
crash between renames is not fully transactional. A fresh extraction is
required after the extractor source changes.

The workspace build --test also runs the existing synthetic content and
dependency checker tests. Native full extraction from the pinned client
and data_hash comparison against a verified Linux extraction remain
operator validation tasks, not demonstrated by these source changes.

### Build evidence and reporting

Each native build invocation creates a new JSON receipt under
out/windows-build/reports. It records source revision and clean/dirty state
before and after, toolchain versions, requested validation step outcomes,
and the four expected executable SHA-256 hashes after a successful Cargo
build. A failed or interrupted step is not recorded as passed; unrequested
steps are explicitly labelled. An incomplete receipt is not a successful
build. Only a receipt from a clean, unchanged revision is suitable for
identifying a candidate release; a passing receipt does not establish
client gameplay, isolation or release readiness. Do not run simultaneous
builds in the same checkout. The receipt is local and must not include
client data or credentials. Send the relevant JSON and failure output
when reporting a build problem.

## Bot worker shutdown (experimental)

The worker accepts an optional --stop-file FILE, using a fresh caller-owned
marker. Creating it requests an orderly worker stop, rather than killing
the process by name. Existing markers are refused at startup. The worker
stops its launch handles, closes the control link and joins currently
tracked spawned workers; previously despawned workers already received
stop requests. The caller removes its marker after process exit. Shutdown
may take time if a worker is blocked in a network operation. No force-stop
of the production server is performed. Native worker lifecycle tests remain
pending.

## Phase 6 launcher preview

The GUI remembers the separate client folder only when Remember folder is
pressed. The JSON under var/windows never stores account names, passwords,
tokens, signup choices, dev mode or network confirmation. Diagnostics checks
the binaries, core content sections and manifest, pinned client, patch
verification and local TCP ports without
launching a client. A free TCP port is not a readiness proof.

The optional experimental dev checkbox selects var/windows/dev/world.dat
instead of the normal var/windows/world.dat. It explicitly enables the
private per-checkout control directory and loopback admin port 8090. Start
bots launches only the control worker (no initial bot roster), and Stop
bots writes its unique stop marker. Stop the worker before stopping the
server; the GUI never kills an owned server to close it. The dashboard
button opens the local URL without passing a credential. The control
folder button opens the directory containing the admin token; copy it
locally into the dashboard yourself, do not send or save it elsewhere.
These controls are opt-in, not native-validated, and do not enable LAN or
connected-host play. Use the separate dev world for all experiments.

## Portable preview packaging (not a standalone EXE)

After a successful native build with --test --smoke --smoke-controls, use
the exact generated build receipt path:

    py -3 -I tools/windows/package.py --receipt out/windows-build/reports/build-<id>.json

This refuses a dirty or changed checkout, an incomplete receipt, any
unexecuted required test, or a changed executable. It uses git archive for
the complete tracked source and license notices, adds only the four
verified native executables and the validated receipt, checks their hashes
inside the ZIP, and prints the ZIP's SHA-256. No user worlds, settings,
tokens, logs, client files, extracted data or dependency registry are
included. The output is under out/windows-dist. Do not share modified builds
without complete corresponding source and the original license and notices.
Python with tkinter is still required for the launcher. The operator must
prepare their own client and content; no network inventory is required. The package
is a preview, not proof of gameplay or an equivalent of the Linux jail.

### Build and real worker validation

The build now compiles and executes a tiny synthetic Rust MSVC program
first to detect a missing target or linker, and runs a locked offline
Cargo check of eve-crypto for that target before the full workspace.
A missing distro dependency still requires review, not an alternate
registry. The controls smoke runner now starts the actual native
eve-bots worker with no roster, asks it to list groups via the authenticated
dashboard, requires the expected empty-group response, and requests a
cooperative stop-file exit. It does not spawn actual pilots or exercise
client gameplay. Preview packaging requires a receipt including the
new dependency-check step. These are new validation paths; execution
on Windows remains pending.

## Shutdown durability reporting

The explicit clean server shutdown now waits for the saver and returns a
failure status if the latest submitted snapshot could not be persisted
or was intentionally diverted to .tainted or .downgrade. A newer successful
whole snapshot clears an earlier write failure. An unsuccessful final
write does not replace the last good file or print a successful shutdown
message. Keep the logs and any staged snapshot for diagnosis; never delete
the old world to work around a sharing violation. No world format change.
Synthetic regression cases cover failed writes and subsequent recovery.

### Windows PowerShell compatibility

Both native ACL verification and network inventory pass a static
UTF-16LE base64 encoded command to Windows PowerShell rather than
depending on nested native argument quoting. This encoding is not
encryption and contains no credentials. The Rust ACL helper now has
a bounded execution timeout; a hung or refused helper never authorizes
a control operation. The bot worker verifies its explicit Windows
control link before starting any workers, in addition to its checks
on reconnect. Start the server first. These paths still require native
validation on a normal Windows profile.

## First-build preflight and portable tests

The dependency notice generator now decodes UTF-8 explicitly and sorts
licence filenames lexically on all hosts. The checker uses portable
slash-separated diagnostics. Windows accounts without symlink creation
privileges skip only the synthetic symlink tests when Windows returns
error 1314; the actual registry checks remain mandatory and the staging
tool still rejects links and reparse points.

Run the independent synthetic tooling tests without Rust, Cargo, a
registry, or a game client:

    py -3 -I tools/windows/build.py --python-only

This is not a native build receipt. The native build still requires
the approved registry and all requested native checks. Registry staging
or missing-registry errors now mark the registry receipt step failed.

## First pinned-content preparation

After building and manually preparing your own separate client copy,
close all server/client/helper processes. Network adapter state is irrelevant.
Run the dedicated operator command:

    py -3 -I tools/windows/prepare_content.py --client 'D:\EVE-offline\tq-offline' --confirm-closed

It uses the pinned build, full sections and sibling ResFiles, checks
manifest paths,
authored input hashes, recorded resource-index MD5s and the existing
full client-backed content --check. Use --check-only to verify an existing
bundle without extracting. It does not patch or launch anything. The
index comparison is not a complete independent checksum of every cached
resource. The launcher also checks authored input freshness before Start
and compares the selected client's resource index before Play. If an
interrupted publication leaves only a backup, new publication is refused
until the operator recovers the old bundle. Native extraction remains
unverified.

## First native build checklist (Phase 7)

Use a local non-elevated Windows 11 x64 account. Install Python 3.11+
with Tkinter, Git, Rust 1.93+ with x86_64-pc-windows-msvc, MSVC build
tools and Windows SDK yourself. Obtain the trusted existing build-image
registry (see Manual build), stage it with prepare_registry.py, and then
from the checkout run:

    .\tools\windows\First-Build.cmd --jobs 4

If the registry has not yet been staged, pass --registry-source followed
by its exported directory to the same command. The wrapper runs the
Python fixture suite first, then registry checks, the MSVC probe, locked
target dependency check, full release build, workspace tests and both
disposable smoke tests. It returns nonzero on failure and does not run
the client. The build and package tools hold one reusable kernel lease
at out/windows-build/build.lock; do not delete it while tools are active.
Inspect the build receipt and console output after completion. Do not
package or launch on a failed build. The GUI additionally verifies that
its own server PID owns the loopback game listener (and dashboard
listener in dev mode), rather than accepting another process's greeting.
The game-port ownership is rechecked immediately before Play, alongside
the content checks. These checks are not an isolation boundary. Connected-host
local play is enabled, but the server still binds only to 127.0.0.1.

First-build evidence available without a native environment: 14 selected
synthetic Python tests passed on Linux using Git-blob-verified source
copies. The full Python suite and native workspace, ACL, extraction and
end-to-end tests remain to be run. No claim of a compiled release.

## Docker-free CI/CD (Phase 8)

The Windows port owner requested hosted CI on 2026-12-03. The
Windows 11 native preview workflow runs on pushes to windows11-port.
The existing upstream PR workflow remains untouched. No deployment
to a user's machine or automatic GitHub release is performed.

The registry job downloads three explicitly versioned Ubuntu 26.04
(resolute) binary packages using signed APT metadata in a temporary
directory. It unpacks them without installing packages or running
maintainer scripts, then stages only the allowed crates and validates
their existing tree digests and notices. This is a candidate source
for the exact same bytes; if they differ, fail rather than change the
lock or hashes. No Docker is needed on either runner or the user's PC.

The audited-windows-registry artifact contains audited-registry.zip.
Extract both the GitHub artifact wrapper and inner ZIP. Point the
existing manual build kit at the resulting windows-registry folder.
The Windows job independently validates the same registry, builds
with MSVC, runs all required tests, and only publishes the portable
preview if package.py accepts the receipt. The runner is Windows
Server 2025 x64, not a Windows 11 desktop. Native CI is not proof
of gameplay or the isolated client environment. Build receipts and
GitHub job logs are the failure evidence. Artifacts expire after 30
days (receipts 14). No client data, saves, tokens or user logs are
uploaded. A red run is not a release.

### CI run 1 registry mismatch

Run 47185421786 downloaded the three signed packages but rejected the
amd64 libc 0.2.178 tree; cfg-if and getrandom matched. The registry
fetcher now logs expected and observed libc digests and tries the same
package revision for other signed Ubuntu architectures. It accepts only
an exact match, then reruns the full existing dependency verifier. This
is a candidate recovery path, not evidence that the original digest
has been recovered. No dependency policy changes or Docker fallback.

### CI run 2 and digest algorithm correction

Run 47186063523 found identical libc digests for all seven available Ubuntu
architectures. The portability audit then identified a concrete algorithm
regression in tree_digest: the pinned digest was calculated with PosixPath
ordering (lexicographic tuples of components), whereas the Windows port
sorted flattened slash-separated strings. For example a/x sorts before a.rs
with the original algorithm and after it with the flattened algorithm.
The verifier now sorts relative path components, preserving the original
case-sensitive POSIX ordering even on Windows. A regression test compares
both algorithms. The fetcher returns to the signed amd64 packages and prints
actual tree digests; no digest or package pin is changed. The next CI run
must confirm the existing audited registry matches.

### CI run 3 and native DNS portability

Run 47186566779 confirmed the original three dependency pins on both
platforms and passed 154 Python tests plus the MSVC probe and crypto
check. Compilation stopped in eve-dns on Unix-only file mode APIs.
The Unix file opener retains its existing permissions. Non-Unix public
file opening is explicitly refused until private ACL support is designed;
the CLI's --log remains Linux-only, with stderr as the portable default.
Synthetic sink tests still exercise Windows writes and loopback sockets.
The build now type-checks all workspace targets before optimized codegen;
the receipt and package gate require that check as well. Native release
and gameplay remain unverified. DNS compilation is not a Windows jail.

### CI run 4: account file portability

The all-target check found three compile errors in a legacy account file
permission test. The repository refusal is now tested on every platform,
Unix chmod coverage stays on Unix, and Windows tests cover private ACL
acceptance and rejection. Windows legacy --accounts FILE is restricted to
accounts.tsv in a verified dedicated SpaceOffline-Control directory under
LocalApplicationData, using the same ACL verification as bot control.
Unverified paths and broad access are refused; the world-account launcher
path is unchanged. Native execution of these tests is still pending.

### CI run 5: native build passed; bot-control fixture correction

Run 47190892359 completed the native optimized MSVC workspace build and
passed 154 Python tests. The bot unit suite passed 2193 tests; 10 of 268
bot integration cases failed at server bind because their fixtures used
ordinary temp directories. Windows fixtures now use unique private
SpaceOffline-Control directories under LocalApplicationData, with the
same real production ACL verifier. The ACL helper reports a fixed failure
category without printing paths or credentials. The native build gate runs
focused ACL and bot-control tests before expensive release compilation,
then server/control smoke tests and the complete workspace suite with
--no-fail-fast. The package gate requires all of them. Hosted job timeout
is 180 minutes to allow the full suite. No tests were removed or disabled.

### CI run 6: profile ACL preflight and private file creation

Run 47269406182 stopped at the parent ACL check, before the focused bot
suite. The helper now reports separate fixed codes 16 (owner), 17 (raw
DACL), 18 (unsupported ACE), 19 (untrusted destructive access), and 20
(private file creation). Parent masks use explicit integers and raw ACE
indexing. A verified owner-rights ACE refers only to the trusted owner.
The default LocalApplicationData location remains; UserProfile is an
alternate OS-reported root subject to all the same ACL checks. Set
SPACE_OFFLINE_CONTROL_ROOT to that verified absolute root if necessary.
Arbitrary locations remain refused regardless of this variable. CI probes
both roots with synthetic files before compiling, selects the first that
passes, and never modifies the profile ACL. New control files are created
with explicit owner and protected DACL, including on elevated hosts.
The existing ACL/worker/complete workspace tests remain required. The
native preflight and subsequent tests must confirm the correction.

### Budgeted CI after run 8

Routine pushes run --targeted (Python, audited registry, compiler check,
focused server regressions and loopback tests only). Linux job capped at
5 minutes, Windows job 25 minutes; no release ZIP or full qualification
is claimed. Manual Actions workflow_dispatch with qualification=true
runs the existing full gates, capped at 50 Windows minutes. If the full
suite cannot fit the cap, run build.py --test --smoke --smoke-controls
locally with the audited registry; package.py still requires all gates.
Job caps limit runner time, not billing multipliers or queue time.
Run 8 proved ACL and both native smokes and all active bot integration
cases. The remaining 12 failures led to clock, path, gateway, socket
fixture and shutdown changes; new Windows raw floating-point digest
baseline records the observed MSVC result without changing the generator
or Linux pin. Cross-platform world equality is not established.

### CI run 9: clock module path correction

Run 47284236637 passed ACL preflight, audited dependencies and Python tests,
then stopped early with five E0433 errors. The real module is
crate::game_clock::clock; correct all five call sites. The targeted runner
now verifies exact test discovery before executing the 13 named unit tests
and runs the full loopback integration binary as before. Missing tests fail
the run instead of yielding a misleading zero-test pass. Native runtime
results are pending; all previous time limits and release gates remain.

### Phase 9: downloadable development preview

Build #10 passed 154 Python, 13 focused Rust and 53 loopback tests. Explicit --preview requires those targeted regressions, bot control tests, optimized binaries and both native smokes. The development-preview ZIP does NOT claim full workspace qualification. Ordinary pushes remain targeted. An explicit windows-preview: commit subject selects preview, or select the preview input for manual dispatch where available. Linux cap 5 min, Windows cap 40 min. Download the artifact and extract its inner ZIP into a fresh folder. Run Setup.cmd with Python 3.11+ and tkinter; it checks four executable hashes against the bundled receipt. Read WINDOWS-PREVIEW.txt, prepare your own pinned client and full bundle using the operator instructions above, and run Launch.cmd on a disconnected host/VM. No automatic install or patching. No client data, personal saves or tokens included. The complete source tarball retains the 18 Linux-only aliases omitted from the Windows tree. No Rust, MSVC or Docker required to run precompiled executables. Human client testing and full qualification remain pending.

### First-run launcher content preparation

A fresh preview intentionally has no out/content/MANIFEST.tsv. Select your own
separate pinned tq-offline folder with sibling ResFiles, close every client,
helper and server, then confirm they are closed.
Click Prepare content; the launcher invokes prepare_content.py in a background
worker, writes a local logs/windows/content-*.log and reports success only after
full extraction and verification. Start server remains blocked on missing or
invalid content. No client patch or launch is performed, no world save is edited,
and no extracted data is distributed. If the operator uses the older preview,
run the existing prepare_content.py command manually instead; launcher-only
updates do not require recompiling the four executables.

### Complete Windows client preparation (operator only)

The repository contains all preparation tools, not the proprietary client. Obtain
build 3720952 (V24.02) lawfully yourself with the complete resource cache. Make a
separate ordinary copy named tq-offline, outside the project (not a symlink,
junction or hard-linked install). Keep ResFiles alongside it. The official
launcher may have a newer unsupported build; do not alter start.ini to fake the
pin. Use a normal Windows user, close all game clients/helpers and servers, before preparing. The Windows port is local-only, not an egress jail.
Host adapters may remain connected.

From the extracted preview root run Prepare-Client.cmd. Select Plan first to
inspect the existing build-specific tool's checks. Prepare and verify requires
explicit confirmation to modify only the separate copy, runs plan/apply/verify,
then unpacks local code.ccp into out/pyc and builds and verifies out/content.
All client-derived files remain in ignored local directories. Verify checks an
existing preparation without applying modifications. Restore uses the existing
backup-aware revert tool; do not play offline again until prepared. No client
is launched or downloaded, no live installation is modified by the workflow,
and no network settings are changed automatically. With separate approval,
Prepare configures the current-user CACHEFOLDER to the sibling ResFiles parent;
Restore can undo that change. See patcher.md for details.

Command-line alternative (PowerShell, from project root):

    .\Prepare-Client.cmd plan --client 'F:\EVE-offline\tq-offline' --confirm-closed
    .\Prepare-Client.cmd prepare --client 'F:\EVE-offline\tq-offline' --confirm-closed --confirm-copy-write --confirm-cache-write
    .\Prepare-Client.cmd verify --client 'F:\EVE-offline\tq-offline' --confirm-closed

Use Launch.cmd after PASS. Select the same offline folder, enable signup for
first login and start the server. Read the extractor error if preparation stops;
no invalid content is accepted. Keep backups and existing worlds; never upload
out/pyc, out/content, client binaries or local logs. Real client preparation and
gameplay on Windows still require the operator's validation.

### Hardened Windows preview

See WINDOWS-QUICKSTART.md at the extracted root for the complete first-run sequence. The preparation tool rejects redirected client paths and hard-linked writable manifest targets; archive corruption reports a specific member. Preparation leaves a pending marker until all checks pass, and binds the generated bytecode tree to the selected local code.ccp hash. Do not delete the marker to force startup: repeat extraction or full Verify. Start server checks the selected client provenance. The native CI logs and package hash are uploaded separately; CI extracts the real ZIP into a fresh path with spaces and executes the read-only setup and CLI help checks before publication. Client cache configuration and real gameplay still require human verification. No automatic changes to network or registry settings.

### Scoped IPv6 addresses and start.ini preparation

The Windows inventory may report numeric IPv6 zone identifiers (for example
fe80::1234%8). Accept a scope only if it matches the row's interface index
and is a valid local/scoped address. Connected interfaces, default routes,
gateway routes and malformed scope identifiers remain refused. Errors identify
the field and interface instead of the generic Invalid network address.
Prepare-Client.cmd now reports the exact pinned start.ini stock/prepared state
and verifies the expected hash after the existing backup-aware preparation tool
has applied the manifest's settings. For build 3720952 the setting is
main.cryptoPack=Placebo. Do not rewrite arbitrary INI files based on their build
number alone: both the original and prepared SHA-256 values must match. Keep
start.ini.eveoffline-orig. If the input hash is unknown, obtain the exact stock
file. The strict inventory remains available as an optional diagnostic; no live client is modified.

### Connectivity-independent local preparation and play

The current preview no longer enforces disconnected-host inventory checks. Earlier build-history references to mandatory disconnection describe older releases. `--confirm-closed` is the process-closure confirmation; `--confirm-disconnected` remains a compatibility alias. Plan, Prepare, Verify and Restore retain pinned hashes, backup-aware writes and local port conflict checks. A functioning IPv4 loopback listener is necessary for actual play, not file preparation. No external services are contacted by the preparation tool, and no client egress or account-ban guarantee is implied.

### Native Windows resource cache verification

The native patcher now reads HKCU\\Software\\CCP\\EVEONLINE\\CACHEFOLDER rather than skipping the Wine-only check. Prepare asks separately before configuring it to the parent of the selected tq-offline folder (not ResFiles itself). Keep the .eveoffline-cachefolder-prior.json file in that copy. Restore with --confirm-cache-write reinstates the prior value, including an unset value, only if it has not been changed externally. This registry value is shared by other EVE clients for the current Windows user. Plan and Verify are read-only with respect to the registry. Verification now reports progress every 10,000 resource-index rows. Historical statements about no registry edits describe earlier previews; no network settings are changed.

### Native code.ccp duplicate member compatibility

The Windows extractor now follows the original extractor's ZIP name lookup and case-insensitive Windows output semantics: the final archive entry for a repeated output path is selected before extraction, and duplicate names and counts are reported. This is for the local pinned archive only; linked, non-regular, encrypted, unsafe and file/directory-colliding members remain errors, with member names in diagnostics. Extraction remains bounded and staged; no bytecode is executed or written back to the client. Keep the pending marker if extraction fails and retry preparation. Bytecode extraction reports progress every 1,000 files.

### Integrated Windows launcher setup and recovery

The launcher now invokes the existing backup-aware client preparation subprocess for Plan, Prepare / repair, Verify and Restore, with separate consent for copy and shared registry writes. Setup & start server chains successful preparation and content validation to native server startup; it never starts after a failed setup. Live log tail is bounded to 12 KB, and the UI shows server/client/bot states. The selected folder is remembered after successful Prepare or Verify, but passwords are not persisted. Start server is available for subsequent sessions, and existing content-only extraction and CLI tools remain available. Prepare avoids a redundant resource-index scan because apply already verifies all selected patches and resources. Desktop interaction and real-client gameplay still require operator tests.

### Native content dependency bundle

The native extractor uses pinned pefile 2024.8.26 and capstone 5.0.9 (Windows x64 wheel) rather than the Linux analysis image's capstone 5.0.1, avoiding its historical pkg_resources dependency. Packaging downloads hash-locked wheels from PyPI, checks their bytes inside the archive and includes the original wheel license metadata. Setup and Prepare run an isolated subprocess smoke that imports the readers, discovers content sections and tests native disassembly. Extraction runs through the same wheel runner, with no pip install or network requests on the player PC. The real client schema guard remains enabled. Python 3.15 and full client content extraction still require real-machine validation.

### Canonical TSV verification on Windows

Core standalone reference generators write UTF-8 with explicit LF, matching the full bundle writer. Final verification remains byte-for-byte, including manifest hashes. An older preview may generate valid LF bundle files but fail the final check because its reference outputs used CRLF. Update the preview and run full content preparation again; the extractor source hash changes and the old bundle must be regenerated, not manually edited. Keep the original client backups and saves.

### First local login and readiness

The real client setup passed all 90 bundle files and client-backed checks, but a first login was refused with signup disabled. The local launcher now defaults to enabling signup for its loopback listener only, visibly shows the active registration mode and reports client exit codes. Operators may still disable signup before startup. Readiness probes check listener ownership before connecting, report specific failure reasons and retry at a lower rate. They retain the protocol greeting and post-probe ownership checks. A TCP probe can end before authentication; an AwaitVersion reset alone is not proof of a client login failure. No credentials or registration choices are saved by the launcher.

### Dev world profile ACL recovery

The launcher preflights the dedicated private control directory with the same checked-in PowerShell helper embedded by the server, before starting the dev world. It tries LocalApplicationData then UserProfile (unless SPACE_OFFLINE_CONTROL_ROOT explicitly selects a root). The server repeats its ACL checks. No profile permissions are changed, no existing unsafe directory is repaired, and no reparse point, non-fixed/non-NTFS volume or unsafe DACL is accepted. More specific error categories identify the refused ancestor. If both candidates fail, keep using the normal world; do not delete either world or stale ledger files. Law NPC slims use a neutral hostility threshold; crimewatch offender targeting remains separate. Real-client overview retesting is required.

### Bot and web operator qualification

In the separate experimental dev world, start the server, start the bot worker, and open the local dashboard. Use the private admin token from the validated control directory (never send it in logs or screenshots). The existing dashboard status, pilots, systems, map, ticks/methods and actions are implemented; the native smoke proves authentication and the real worker list relay, not a loaded real-client population. Test one allied miner first, then pause/resume/despawn and verify persistence after clean restart. Increase populations gradually only with measured tick latency, memory and disk writes. The launcher now permits a cooperative server stop even before readiness (no running client/worker or busy operation), and provides separate server and worker log views. Normal and dev worlds remain separate. The dashboard remains loopback-only on Windows.

### Profile Git repositories and private control files

A profile may contain Git metadata (for example a dotfiles worktree). The helper no longer rejects the whole profile for this reason. The dedicated directory must still be a non-reparse private directory on fixed NTFS with the original restrictive ACL, and may not itself contain a .git marker. Before control files are created, the helper atomically creates an owner-only .gitignore containing `*`, and checks its exact contents and private ACL on subsequent operations. An existing nonempty unguarded control directory inside a repository is refused; never reuse or delete its credentials blindly. The ignore guard prevents accidental new Git additions, not forced staging or files already tracked by Git. Do not force-add control files. Legacy accounts.tsv repository refusal remains unchanged. No parent profile ACL or repository configuration is modified.

### R1.0 production administration (first implementation)

Production administration uses the ordinary world and normal account/market/training rules; it does not pass --dev. It uses a distinct private `SpaceOffline-Control-prod-<installation hash>` directory, the same loopback admin port and ACL checks, and displays the mode in the launcher and web status. The server's existing bot-control directory lease remains in use for credentials and prevents concurrent sharing. The internal bot relay is still created by the existing server startup code, but developer commands are refused both by the existing world gate and by the HTTP action gate before enqueue. No production bot worker starts from the launcher. The dev worker remains available only in the separately marked dev world. A future production bot provisioner must not reuse dev top-up, skills, fitting or corporation grants. See goal.md for qualification and remaining work.

R1.0 follow-up: the server now has an internal fresh production bot identity helper (ordinary player role and normal starting rules, no GM grants), but the production dashboard intentionally cannot spawn bots yet. CONCORD presentation uses neutral standing sentinels outside the ordinary standing range; existing crimewatch behaviour is unchanged. Retest neutral patrols and actual hostile response separately.
