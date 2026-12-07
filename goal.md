# Windows 11 native port

Branch: windows11-port. Scope: Windows 11 x64, offline/local play first.
Owner requested CI/CD on 2026-12-03: Windows-port-only hosted CI and validated artifact delivery. No PR or main merge until requested.
Preserve the Linux workflow, dependency allowlist, lock and digests.
Never distribute client files, extracted data, credentials or saves.

## Milestones

- [x] M1 repository and toolchain audit; branch based on 85c9dea5.
- [x] M1 native offline Cargo build entry point and portable digest ordering.
- [x] M1 prevent Windows process termination during stale-content cleanup.
- [x] M1 source: stage only allowlisted distro crates from a trusted exported registry, verify digests before publication, refuse existing destinations, integrate into Windows build.
- [x] M1 source: unique local build receipts with revision, clean-tree state, toolchain, binary hashes and requested-step results.
- [x] M1 source: early native MSVC link-and-run probe and locked offline target dependency check before full compilation.
- [x] M1 source: UTF-8 and portable licence order; normal-user Windows synthetic symlink-test handling; independent Python-only test entry point.
- [x] M1 source: exclusive native build/package lease and First-Build.cmd full validation entry point.
- [x] M1 source: Docker-free signed Ubuntu archive registry acquisition and hosted Windows build workflow; exact existing crate digests remain mandatory.
- [ ] M1 validate actual MSVC release build and full tests using verified apt registry; confirm distro getrandom supports MSVC without changing dependencies.
- [x] M2 source: native Windows extraction writer lease and failed bundle-publication rollback; synthetic regression tests.
- [x] M2 source: operator-only full pinned content preparation/check entry point, authored input and selected client source provenance, safe manifest paths and backup recovery refusal.
- [ ] M2 native extraction and complete pinned bundle check on Windows.
- [x] M2 initial Rust audit: world kernel locking, snapshot replacement, Linux scheduler, bot/admin token file portability.
- [x] M2 fix Unix-only token imports; disable disk-backed bot/admin control on non-Unix until private ACL support exists; add bounded Windows save retry and regression coverage (source only).
- [x] M2 manual smoke runner: real greeting, concurrent world edit refusal, graceful stop and restart of a disposable world (source only).
- [x] M2 source: propagate last asynchronous save failure/diversion to explicit shutdown exit status; regression cases for failure and recovery.
- [ ] M2 complete full workspace platform audit and run native persistence / lock tests.
- [x] M2 source implementation: dedicated NTFS ACL-backed control directory, verified token readers, exclusive directory lease, opt-in loopback admin and bot control.
- [x] M2 add Windows ACL positive/negative unit tests and manual authenticated dashboard/bot-link smoke runner (source only).
- [x] M2 source: extend controls smoke to exercise a real worker through authenticated dashboard list and cooperative shutdown, plus stop-marker regression.
- [x] M2 source: bounded ACL-helper execution, UTF-16LE encoded PowerShell command transport, and fail-fast Windows worker ACL check.
- [ ] M2 execute native ACL tests and dashboard/bot worker integration before considering controls supported.
- [x] M3 experimental GUI launcher, account input, loopback server lifecycle and client launch parameters (source only).
- [x] M3 launcher readiness now uses the existing protocol greeting probe in a background worker; no stop-file request before readiness.
- [x] M3 source: verify Windows game/admin listener ownership against the launched server PID before ready; recheck game ownership before Play.
- [ ] M3 run full synthetic launcher and smoke tests and Windows end-to-end lifecycle validation.
- [x] M3 source: read-only Windows disconnected-host network inventory and fail-closed IPv4/IPv6 adapter, interface and route checks; synthetic tests.
- [x] M3 source: launcher checks fresh network inventory before Play, periodically rechecks while playing and latches refusal/terminates only the owned client on a detected failure.
- [ ] M3 run Windows preflight and launcher tests; verify an isolated Windows host/VM and its helper processes, DNS, IPv6 and absence of egress.
- [ ] M3 design a genuine connected-host Windows network boundary before any connected-host or LAN client support.
- [ ] M3 human test on a personally installed, separately prepared pinned client.
- [x] M4 source foundation: optional bot worker stop-file lifecycle and join of tracked spawned workers.
- [x] M3 source: save only client folder preference; read-only diagnostics; core bundle checks; separate dev world, dashboard link and cooperative worker controls (explicit experimental opt-in).
- [ ] M4 validate bot controls, second client and LAN (only after isolation and security validation).
- [x] M4 source: local preview packaging gate requires same clean Git revision, passing requested native build and all regression/smoke checks, and matching executable hashes; ZIP includes complete tracked source and notices.
- [ ] M4 execute validated portable preview packaging and test on a fresh Windows host; standalone launcher EXE, release validation.

A source change is not a successful build or verified gameplay. Do not mark
those checks complete without actual evidence. No assumptions about the live
client build: use tools/builds.tsv and the existing manifest checks.

## First-build evidence (Phase 7)

Executed on Linux/Python 3.13.5 using source copies checked byte-for-byte
by Git blob hash against the branch: 2 build receipt tests, 7 network
inventory/encoding tests, 3 bundle provenance tests and 2 listener ownership
parser tests (14 passed, 0 failed).
This is not a native run, a complete Python suite, an MSVC compilation,
an ACL test or gameplay validation. The local environment lacks Rust,
Cargo, Docker and GitHub DNS access; the audited apt registry has not
been supplied to a Windows build host. The first native build is now
the next validation milestone; avoid feature churn until its receipt
and logs reveal actual failures.

CI run 1 (47185421786): signed downloads passed; libc tree digest mismatch;
Windows job skipped. Follow-up: exact-match signed architecture candidates
and explicit digest logs. Await CI evidence; no hashes changed.

CI run 2 (47186063523): every available Ubuntu architecture returned the
same libc hash under the port's flattened-path ordering. Audit found the
original digest algorithm used POSIX path-component ordering, not flattened
strings. Restore the original case-sensitive component ordering on every OS;
add a regression fixture that distinguishes both sorts. Remove the ineffective
architecture search. All dependency pins remain unchanged. CI must confirm
whether the original libc digest is reproduced.

CI run 3 (47186566779): original dependency digests verified on Linux and
Windows; registry artifact published; all 154 Python tests passed; MSVC
link/run and eve-crypto target check passed. Release compilation failed
in eve-dns on Unix-only OpenOptionsExt and mode. Preserve Unix private
query files, reject unverified non-Unix file logging, retain synthetic
sink tests and platform refusal tests. Add workspace-wide all-targets
cargo check as a required receipt step before release optimization.
Native release, Rust tests and smoke/packaging still pending.

CI run 4 (47188312635): registry, 154 Python tests, native crypto and DNS
checking passed; workspace all-target check failed only on Unix permission
APIs in accounts.rs tests. Split repository refusal (portable) from Unix
mode-bit tests, add Windows unverified-directory refusal and native ACL
positive/negative tests. Windows legacy accounts.tsv now requires the same
private NTFS verifier as other control files; world-account sign-up is
unchanged. Removed a Unix-only test import warning. Await native check,
release, runtime tests and smoke evidence; no test gate bypassed.

CI run 5 (47190892359): all 154 Python tests, audited registry, MSVC
probe, crypto, workspace all-target check and optimized native release
build passed. Bot unit suite: 2193 passed, 6 ignored; integration suite:
257 passed, 10 failed, 1 ignored. All ten failures were bot_ctl fixtures
using ordinary temp paths incompatible with Windows private-control policy.
Use unique LocalApplicationData control paths in those fixtures, verify
fixture link ACLs, add fixed helper failure categories, run focused ACL
and bot-control tests first, then release, smoke and complete workspace
tests with --no-fail-fast. Packaging still requires all steps. Full native
runtime validation pending; no gameplay or Windows desktop claim.

CI run 6 (47269406182): Python and all-target workspace check passed;
three native ACL tests failed at the parent-access-control stage. Refine
parent checks with explicit integer masks, indexed raw ACE checks and
separate refusal codes; support the OS-reported UserProfile root as a
verified alternative to LocalApplicationData. Both roots retain the same
strict parent and child verification. Create files atomically with an
explicit private security descriptor rather than relying on default owner
inheritance. Hosted preflight runs the real helper before any Rust build;
selects only a successfully verified root for fixtures, launcher and smoke.
No profile ACL changes, no permission bypass, no test skipped. Precise
underlying parent refusal and successful native runtime remain unconfirmed.

CI run 8 (47273397360): ACL preflight, four ACL tests, bot controls,
release compilation, server lifecycle and real worker smoke passed.
Full bot integration: 267 passed, 1 ignored; server lib 7167 passed,
9 failed, 32 ignored; loopback 50 passed, 3 failed. Routine CI now runs
only the targeted regressions, Python tests and all-target check; hard
job budgets Linux 5 min and Windows 25 min. Explicit manual full run
Windows 50 min, no automatic release qualification. A full suite may
exceed that cap; run locally with --test --smoke --smoke-controls if so.
No packaging from targeted receipts. Fix platform path assertion, clock
seam and shared sweep test, gateway wait, deterministic per-pass partial
writes, orderly client FIN and bounded Windows read polling. Keep original
population pin and add independently observed MSVC exact-bit baseline;
cross-platform generated coordinate equivalence not demonstrated. Native
validation of these changes is pending.

CI run 9 (47284236637): budgeted run stopped at workspace check with five
E0433 errors introduced in run 8's follow-up: the clock module is hosted
under crate::game_clock::clock (confirmed lib.rs, game_clock.rs and clock.rs),
not crate::clock. Correct all five references across conn, private_acl and
store. Targeted validation now checks discovery of all 13 exact unit test
names (nine prior failures plus four ACL cases) before executing them, and
retains the complete loopback integration suite. Keep 5/25-minute automatic
job caps and manual full qualification; no change to package gates or
registry pins. Runtime corrections from run 8 still require native retest.

Run 10 (47292446236): 154 Python, 13 exact unit and 53 loopback tests passed; all 12 run-8 failures retested. Phase 9: explicit development preview mode requires targeted regression, focused bot controls, optimized binaries and both native smoke tests. Separate packaging gate and explicit development label; full qualification unchanged. Include complete source tarball, omit 18 known Linux browser aliases from unpacked Windows tree. Root setup and launcher scripts. One windows-preview: push selects preview instead of duplicate automatic validation. 5+40 minute job caps. Native packaging and human pinned-client gameplay pending.

Build 11 (47296343189): native development preview, both smokes and package upload passed. Operator reported missing out/content/MANIFEST.tsv in the fresh package. Expected absent local data; improve first-run launcher with explicit Prepare content action, background extraction and full verification, local failure log, actionable missing-manifest guidance, and synthetic command/manifest/isolation tests. No Rust change, no automatic client patch, no save changes. Native extraction on the operator's pinned client remains unverified.

Owner approved publishing complete local-only client preparation tools on 2026-12-04, not client data. Add operator menu and explicit command-line plan/prepare/verify/restore wrapper around the existing backup-aware tool. Add bounded path-safe local code.ccp unpacking, fresh staging and full preparation lease; generate out/pyc before content extraction, retain verification and offline checks. Add five synthetic archive/command tests and guide. No automatic client download, launch, registry change or release qualification. Native operator validation pending.

Run 13 (47305513241): 163 Python, 13 targeted Rust and 53 loopback tests green. Harden first-run preparation against redirected paths, hard-linked writable files, corrupt/truncated bytecode, incomplete extraction and mismatched source archive. Persistent pending marker blocks startup until verification; verify selected client provenance before server start. Add root quickstart, package-required tool checks, SHA256 sidecar, native build/package log artifacts and extracted-package setup smoke. Explicit fresh preview rebuild requested by owner; 5+40 minute cap, no full-suite claim or client data in CI. Native package and real client validation pending.

Run 14 (47309345915): hardened native preview succeeded. Operator reported
Invalid network address before setup. Correct numeric IPv6 scope handling for
matching interface-local addresses, retain gateway/connected-interface refusal,
add diagnostic context and synthetic coverage. Report pinned start.ini state and
verify the exact prepared hash after the existing backup-aware tool. Do not
accept a build-number-only file rewrite. Actual inventory and local client
preparation still require operator verification. Targeted CI only.

## Integrated Windows launcher modernization

- [x] Build 18 (47352921016) native preview CI, packaging and fresh-package setup checks passed; real code.ccp extraction retest pending.
- [x] Source: integrated explicit-consent client setup, repair/plan/verify/restore, setup-and-start, local port and content preflight, bounded live logs and state display. Avoid duplicate resource verification during Prepare.
- [ ] Verify integrated launcher manually on Windows with the pinned client, full content extraction, account creation, login and gameplay.
- [ ] Full Windows workspace qualification and sustained real-client save/reload testing.
- [ ] Standalone graphical launcher packaging and in-place upgrade UX; never overwrite existing worlds or client backups.

- [x] Real Windows client validation: 126,919 resource rows passed; 13,150 unique bytecode members extracted, 21 duplicates handled. Stage 2 revealed missing native pefile/capstone.
- [x] Source: hash-pinned native wheel bundle and isolated extractor, early dependency/reader smoke, extracted-package smoke, native diagnostic and synthetic regression tests.
- [ ] Revalidate stage 2 and 3 with the actual client; verify Python 3.15 and live gameplay.

- [x] Build #19 failure investigated: launcher refresh listener callback had an indentation regression. Corrected and added compile-only checks for all Windows Python scripts before native test execution.

- [x] Build #21 failure: Windows ZipInfo normalized the malformed backslash test fixture. Validate orig_filename and use raw equal-length ZIP header replacements in the regression test. Confirmed both dependency wheel checksums against PyPI; added early native dependency import/DLL/section probe before Rust compilation and reuse verified wheels in packaging. CI retest pending.

- [x] Build #22 (47361490306): exact pinned wheel downloads and SHA-256 verified; runtime version-string assertion failed before native compile. Use distribution METADATA scoped to the verified wheel tree, log module versions separately, retain native library provenance and strengthen x86-64 detail/PE-parser probes. Add synthetic subprocess regression and upload early dependency logs. CI retest pending.

- [x] Real client reached full extraction and final content checks; five standalone reference writers used platform-default CRLF on Windows, while bundle writer uses LF. Set explicit LF in celestials, asteroids, typedata, skills and pi_statics. Keep byte-exact comparisons and hashes; add real CLI writer fixtures and negative content verification cases. Native CI and real client retest pending.

- [x] Real Windows preparation with Python 3.15: all 90 content files extracted, all five canonical LF references byte-identical, final checks 0 failures. Native server opened game/chat/gateway listeners and cleanly saved world on exit. Real login refused because signup was off; default local-only signup on with visible mode and explicit opt-out; improve readiness probe diagnostics and rate. Real successful login/gameplay retest pending.

- [x] Real Windows client login, station, market purchase/wallet, skills queue, fitting, mining, NPC combat and stargate travel demonstrated in screenshots. Dev mode failed private ACL stage 11; add safe profile fallback and specific refusal codes before startup. Law NPC slim hostility corrected for neutral pilots without changing offender targeting. [ ] Real-client overview retest, dev controls retest, agent portraits investigation (no verified local portrait service yet), persistence and sustained load qualification.

## Native server + bots + web control qualification (2026-12-04)

- [x] Existing CI #24 native preview passes; real client setup, login, station, market/wallet, skills, fitting, mining, combat and gate travel demonstrated. #25 superseded/cancelled, #26 in progress at audit.
- [x] Existing control smoke verifies dashboard token rejection/acceptance, real worker authenticated link/list, graceful stop. Bot control integration tests exercise spawn, login, pause/resume, despawn and hull cleanup; not proof of real-content bot load.
- [x] Source audit fixes: allow cooperative stop even before readiness, provided no client/worker or operation is active; expose separate bounded bot and server log tails in launcher.
- [ ] P0: verify private control fallback on operator PC; verify package carries helper and exact selected root; dev world boots, dashboard token and real worker connect. If both profile roots refused, diagnose actual ACL/volume/ancestor; never bypass ACL.
- [ ] P0: real-client dev world + dashboard spawn one allied miner, list/pause/resume/despawn; verify account/character and item/ISK persistence across graceful restart. Dev world has separate saves and dev privileges, not a normal survival world.
- [ ] P1: real-content worker smoke and graduated 5/20/50 bot soak; record tick p95, max latency, RAM/CPU, disk writes, account creation throughput, worker exit/reconnect and group cleanup; test simultaneous human flight, market and combat. Establish cap from measured data, not connection limit.
- [ ] P1: safe backup/restore and version update; operational bot roster/start policy, web dashboard action/metrics UI, clear authentication and no external exposure. Do not transfer dev saves to normal world or enable normal-world GM powers without explicit design.
- [ ] P1: full Windows workspace tests, published qualification receipt. Existing preview gate is targeted tests, not full qualification.
- [ ] P2: gameplay correctness backlog: NPC neutral classification incl. non-law types, agent portraits (offline asset source unresolved), population rows with no matching dungeons, wormhole mapping, gateway unsupported methods; validate each against pinned client; do not invent mappings or suppress warnings.

- [x] Operator reported code 23 for both approved profile roots. Scope repository refusal to the private control directory itself; tolerate a Git ancestor with an atomically created owner-only ignore-all guard, refuse pre-existing unguarded control contents inside a worktree, and verify guard on every control access. Retain all NTFS, reparse, owner and ACL checks. Add targeted native regression for guard tampering and a nested repository. Actual operator ancestor and retest pending.

- [x] Operator reports active skill queue but Neocom says no skill training, including relog. Identified missing OnNewSkillQueueSaved on normal save and hardcoded None training fields in character selection. Publish authoritative queue on save and level completion, report live training summary on selection including persisted queues, preserve pause/empty semantics, add focused regression and targeted CI. Real Neocom visual retest pending; no change to skill rates/SP calculations.


## Space Offline Server R1–R2 roadmap (continue from here in future chats)

**Repository:** `xrizonx/space-offline`, `windows11-port`; pinned client 3720952, Windows 11 x64 native, no Docker, local-only loopback. Read this file and latest CI receipts before modifying code. Preserve normal and dev worlds, client backups, private tokens and saves. Never claim tests passed until CI/logs prove it. Do not release an unqualified build as stable. Work in small commits and update the checklist with evidence and next actionable blockers after each milestone.

**Verified baseline:** build #30 (47391327427) passed CI. Operator screenshots confirm real login, market/wallet, training, fitting, mining, combat, stargates, corrected Neocom training indicator and authenticated web dashboard on Dev World. Dashboard displayed 1 human, 0 bots; p95 0.37 ms and one open-minute max 434.76 ms. Actual bot gameplay and soak not yet proved. Preserve #30 as baseline.

| Release | Goal | Status |
|---|---|---|
| R1.0 | Normal-world admin separated from development cheats; safe production bot permission design | In progress: admin slice implemented, production bot provisioning outstanding |
| R1.1 | Persistent playerbot population manager; normal account/ship/skill/economy progression | Pending |
| R1.2 | Global bot cap, login throttle for every spawn, adaptive scheduler, reconnect/backoff, measured CPU/RAM/SSD | Pending |
| R1.3 | Modern dashboard with overview, bot management, live logs, performance and universe | Pending |
| R1.4 | Account/character administration with audit and permission controls | Pending |
| R1.5 | Editable economy/gameplay settings with validation | Pending |
| R1.6 | Save integrity, backups, restore, crash recovery; benchmark existing async coalesced store before considering SQLite | Pending |
| R1.7 | NPC standings, offline portraits, missing gateway and dungeon services | Pending |
| R1.8 | Native Windows unattended service and graceful lifecycle | Pending |
| R1.9 | Integrated launcher, safe updates and recovery | Pending |
| R2.0 | Full Windows suite, real client and long-running populated-world qualification | Pending |

### R1.0 acceptance gates

- [x] Source: launcher opt-in normal-world dashboard without --dev, isolated production/dev control folders, status and mode indicators; no implicit world migration.
- [x] Source: authenticated API exposes actual mode and refuses developer bot actions before enqueue in production; dashboard disables these controls. Existing world-level dev gate retained. Dev worker unchanged.
- [x] Source: synthetic launcher, Rust HTTP refusal tests and native normal-world dashboard smoke added to CI. Main README, quickstart and Windows guide updated.
- [ ] CI passes new preview including normal and dev smoke tests; real operator validates normal world starting funds/market, dashboard save, broadcast, graceful restart and mode separation.
- [ ] Design and implement explicit production bot identity and least-privilege provisioner without dev corp/ship/SP/ISK grants; investigate normal society worker and authenticated lifecycle. Existing dev spawn provisions corporations and developer loadouts, and bypasses worker login and online budget; do not enable that code in a normal world. Keep production bot spawn disabled until tested.
- [ ] Run staged 1/5/20/50 bot tests with real client and persistence, then move to R1.1. Diagnose the measured max tick spike with existing profiling before optimizing blindly.

### R1.0 continuation: neutral law overview and production bot identity

- [x] Operator screenshot confirms CONCORD Police/SWAT still red after prior zero-threshold fix. Client protocol notes (`docs/re/npc-behaviors.md` §5.1) establish inclusive `standing <= hostile_response_threshold`: zero is hostile at neutral standing. Use (-11,+11) for law NPCs and CONCORD-owned ships; leave pirate data and actual attack notifications/crimewatch unchanged. Add direct and real checkpoint regressions. Real overview retest pending.
- [x] Source: fresh production bot identity helper uses player role, random password, bot-marked world account and ordinary character creation, refuses dev worlds and existing account/character names. No dev grants; regression covers balance, role, collision, snapshot and dev refusal. Not connected to API or worker yet; no claim of live production bots.
- [ ] Next R1.0: integrate durable credential delivery and normal-progression worker lifecycle, with authenticated bounded spawn requests, account ownership/collision handling, crash-safe roster and actual live qualification. Keep legacy dev spawn blocked on production. CI/real-machine checks pending.

### R1.0 owner and Agency diagnostics

- [x] Operator confirms CONCORD fixed; build #32 passed CI.
- [x] Source: opt-in first-local-admin for normal local world, under signup write lock, actual loopback peer, no botnames, no existing promotion. Launcher enables on normal signup. Existing owner can use offline --grant. Web token remains separate.
- [x] Agency investigation: GetAgents already implements required Rowset and bound replay methods. Add pool/located count log and station-system closure check. Exact cause of empty Agency not confirmed; inspect client exceptions and server method logs when opened. Content extractor changed; regenerate verified bundle if hash differs.

- [x] Source: bounded production dashboard relay accepts spawn GROUP (one neutral miner), list, pause/resume/despawn; player-only accounts, closed worker without dev setup, 20 persistent identity cap, no destructive despawn. Preview does not restore/reuse identities or recover failed relays; account may remain after failure. CI and actual spawn test pending.

- [x] Added native production worker authentication/list/cooperative-stop smoke to CI (no actual bot spawn in synthetic world; real content test pending). Latest CI must pass before use.

### R1.0 follow-up after build #35 (47410319069)

- [x] #35 CI passed; operator confirms first new human admin works. Agency Security Agents remains stuck on loading; reported dev spawn controls locked and production names not reusable.
- [x] Source: summarize routine loopback close/reset/abort (10053/10054) at most once per minute, retain all protocol/timeout/remote errors. Focused tests.
- [x] Source: separate developer and production spawn forms with explicit authenticated server mode; dev fields include skills, count, role, side, ship, system. Production restart is explicit after despawn/offline, reuses eligible bot identity and rotates random password; cap applies only to new identities. No automatic roster restore or guarantee of recovery if worker still holds group; no human or GM reuse.
- [x] Source: bounded first-call/answer diagnostics for agentMgr and epicArcStatus, avoid repeated catalogue count logs. No confirmed Agency fix: need fresh server log around click including UNANSWERED and agent calls, plus client exception if available. Preserve known wire shapes; do not invent unsupported responses.
- [ ] New CI and actual developer controls, restart and Agency retest; investigate other subsystems from real logs. R1.0 not complete.

- [x] Follow-up: preserve canonical bot group spelling for case-insensitive restart, hide spawn forms until server mode is authenticated, summarize repeated identical unanswered RPCs per session (first and every 100; existing totals retained). First missing RPC still appears for Agency diagnosis.

### Agency audit after build #35 real-client logs

- [x] Real data: complete setup 0 failures, 10,972 agent rows (10,970 located), 2,892 missions, bound agent dialogue and objective requests served; first local GM login and closed miner login/acquisition/undock confirmed; clean save. No evidence yet of Agency UI's exact exception. `alert.SendClientStackTraceAlert` did arrive at login; raw captures disabled. Add bounded, deduplicated source-frame/class-only client-error summaries (no locals/raw messages) to diagnose next Agency run. Correct missing NPC corp/faction owner and corp ticker lookups from the existing verified NPC catalogue; do not invent agent names.
- [x] Build #37 failed sanctioned clock test from newly added logging timers; use project's wall clock, preserve test gate. Avoid AwaitVersion state lines for routine local resets; authenticated session summaries and protocol errors retained.
- [ ] Real Agency retest with [client-error] frames; no claim spinner fixed until verified. Bot shutdown interruption occurred after stop request, not proof of mining failure or crash; test mining/ore sale and restart separately. Population/wormhole unmatched mappings and offline gateway 404s remain content/protocol investigation; no guessed dungeons or blanket HTTP success.

## Offline client gameplay compatibility (Agency R1)

- [x] R1.0 source: opt-in native Windows client `/fileLogDirectory` and server `--capture` in a fresh ACL-verified diagnostic directory, separate from control tokens; disabled by default. No automatic upload, client modification or changes to launch isolation. Synthetic regression cases added; CI and real client evidence pending.
- [ ] R1.0 verify actual client log creation, capture decoding and Agency traceback on build 3720952; distinguish repository failures from the spinner's causal failure.
- [ ] R1.1 identify exact pinned client content contracts and implement verified local repository responses; never return arbitrary empty success to content checkpoint requests.
- [ ] R1.2 restore native Security, Distribution, Mining and Career agent cards and filters; preserve agent mission engine and standing rules. Verify actual rendered results with the pinned client.
- [ ] R1.3 restore Agency encounters, exploration, resource harvesting and epic arc discovery from local supported content.
- [ ] R1.4 recover safely from failed asynchronous loading, add focused tests for unsupported features, and preserve data/eligibility semantics.
- [ ] R1.5 integrate optional build-specific compatibility recipes with verification, rollback, isolated client copy and native CI; no extracted client code or data in Git.

Operator test: tick Agency diagnostics before starting the server, launch the separate pinned client, reproduce the spinner, close client and stop server normally. Open Agency logs. Inspect/redact both client logs and captures before sharing; they can contain sensitive information. Do not upload the directory to a repository. No native Agency fix is claimed by the diagnostic feature alone.

### Agency R1.0 packaging follow-up

Run 47484680119 succeeded in targeted mode; development release build, package, extraction check and preview upload were skipped by the existing commit-subject mode selector. Preserve the 5+25 minute routine and 5+40 minute preview budgets. Explicit preview request for this follow-up; manual dispatch defaults to preview with an opt-out, and the run summary explains the mode and outcome. Validate the ZIP sidecar before extraction. Include `evecap.exe` in native release receipts, package verification and Setup command-help smoke so captures can be decoded without Rust. Synthetic missing/changed decoder regression added. Native preview CI and Agency gameplay verification pending.

### Agency R1.2 evidence-driven locator field repair

- [x] Source: operator client log on pinned 3720952 at 2026-12-05 07:03:11 UTC identifies AttributeError isLocatorAgent in Agency agentContentPiece.IsLocatorAgent while constructing the native card. Add the exact field as a boolean alias of isLocator to every pool, epic-arc placeholder and station fallback row. Preserve all existing fields, types, order and mission logic. Pin both field names and locator true/false in focused Rust tests. Native rendering retest pending.
- [x] Source: optional local read-only portrait library, validates numeric NPC character IDs against the installed agent bundle, supports ID and ID_size JPEG/PNG files and local legacy/modern URL routes, bound only to 127.0.0.1; no client data committed and no remote fetch. Tests and operator documentation added. Native image-server/cache binding remains unverified; do not mark portraits fixed until the pinned client actually renders the reused image.
- [ ] R1.1 remaining independent Flatbuffer content checkpoint failures; no speculative empty success.

### R1.2.1 launcher integration

- [x] Source: optional launcher portrait panel, persisted folder/opt-in only, background coverage scan, automatic launcher-owned loopback HTTP service, preview sample, lifecycle/error reporting, package file checks and synthetic preference/lifecycle regressions. Service failure is nonfatal to gameplay; native image routing remains outstanding.
- [x] CI correction: run 47493139035 failed targeted discovery because both new agent tests are in service::agents::pool_tests, not service::agents::tests. Correct the names; retain mandatory execution. New preview and native test results pending.

### R1.2 native acceptance and R1.3 player appearance

- [x] Operator 2026-12-05 08:08 UTC screenshot: Security Agent Finder renders 30 results, NPC portraits, names, corporation, security and jumps. The earlier locator alias is live-verified for this view. CI 47494007274 completed successful preview/package gates. Exact NPC portrait source (native NPC renderer/cache vs loopback service) was not isolated.
- [x] Source: bounded player creator appearance persistence, recognized KeyVal and four named NEWOBJ paperdoll row forms, native single/batch reads and flat pose settings, neutral missing modifier/sculpt weights in cloned replies. Cross-check against CJ-SPT/Eden build 3662168 research; pinned 3720952 native rendering still needs testing. No fabricated default or retroactive recovery of discarded creator data. New delta kind uses existing additive format backup behavior. Add focused save/reload and malformed/batch tests.
- [x] Source: local portrait library matches owned players in the selected stopped world as well as NPC IDs, reports separate coverage; restart to include newly created characters. Normal/dev ID namespaces may overlap, so keep distinct libraries where necessary. Local HTTP image routing not verified.
- [x] Source: local read-only client contract inventory reports candidate modules for portraits, cache and cosmetic overlay symbols; no client code published. Launcher inspection button and visibly disabled Hide Carbon.io checkbox pending a verified cosmetic setting. Do not disable CarbonIO networking.
- [ ] Native existing player portrait recovery (old creator data was discarded), default fallback from locally extracted compatible catalogue or verified local cache/HTTP routing; re-test newly created pilot selection, Neocom, chat and Show Info.
- [ ] Verify exact 3720952 overlay switch, then enable launcher checkbox with reversible behavior.
- [ ] Remaining older log exceptions are Flatbuffer content absence, pre-selection title authorization, localization and expected blocked telemetry. Do not replace checkpoints with invented successful payloads or relax authentication. Audit other views with new diagnostics as exercised.

### L1 native Rust launcher migration

- [x] Source: dependency-free Rust launch core for server and bot plans, explicit normal/dev separation, loopback and signup/admin policy, diagnostics flags, production bot caps, Unicode paths and bounded non-shell output. Existing GUI compares plans exactly before starting real processes. Optional legacy fallback. Unchanged private ACL, content and client checks.
- [x] Source: package/receipt verification, native unit tests and 18 cross-language policy cases in build and extracted-package setup. Skip log-tail rereads when the path/size/timestamps are unchanged. No runtime benchmark claimed.
- [ ] CI compile, unit and package smoke results on isolated windows11-rust-launcher branch; existing Windows player portrait build not cancelled.
- [ ] L2 native owned-process supervisor and cooperative stop; migrate status/log streaming without losing diagnostics.
- [ ] L3 native settings, private ACL/client verification bridge and native portrait service.
- [ ] L4 full graphical launcher, credentials, controls and all maintenance actions; preserve separate client setup/extraction tools until migrated.
- [ ] L5 operator acceptance and rollback; replace default Python GUI only after full parity and native Windows tests. Carbon.io cosmetic switch and native player rendering remain separate unresolved features.

### L2 native owned-child supervision and branch synchronization

- [x] Branch check: windows11-port at 5063de7 is the ancestor of windows11-rust-launcher at 1699e9b. No common-source conflict at L2 start. On each development pass, compare both heads, integrate common fixes on the Windows port then merge into Rust branch; never force-push or merge experimental launcher work into the port before qualification. This is a development procedure, not unattended synchronization.
- [x] Source: optional Rust-owned server/bot child handles, actual child PID handshake, combined output log, cooperative stop on control-pipe close, native exit status, fresh managed stop/log paths, refusal of linked paths and existing files. Preserve stop markers on nonzero exit. Python retains client ownership, ACL and preflight, listener checks, dashboard, portraits and fallback. Native supervisor off by default.
- [x] Source: native path-policy regression, cross-language fixture tests in build and extracted package for PID, stop marker, log and exit status; legacy stop regression retained.
- [ ] L2 Windows compile, real server/bot lifecycle and crash/recovery acceptance; native client supervision, log/status event transport and performance measurements. No live parity claim.

### L2.1 / L3.1 native portrait indexing and supervision diagnostics

- [x] Source: bound supervisor stderr capture, PID handshake timeout requests cooperative stop, keep independent stop/status warning flags, surface errors without force-killing. Actual Windows lifecycle still needs acceptance; independently launched native supervisors cannot guarantee bot-before-server ordering on simultaneous GUI crash.
- [x] Source: Rust read-only agent and owned-player indexer; bounded scan, duplicate exclusion, supported size/format rules, Unicode paths, reparse checks, bounded signature/trailer reads (not full image reads), world selection retained, no image writes. Optional experimental launcher toggle; native failure falls back to existing Python indexing with explicit status. Existing exclusive Windows HTTP listener and on-request image validation retained. Cross-language synthetic coverage/index/HTTP tests added to release and extracted-package smoke. No benchmark or native in-game image routing claim.
- [ ] L3.2: native HTTP listener with verified Windows exclusive port ownership, preferences and private directory/ACL integration. L2 real server/client/bot shutdown tests and native client supervisor pending.

### L3.2 shared settings and Windows trust controls

- [x] Source: Rust preference reader/writer for the existing schema-1 JSON files, bounded strict fields, Unicode and escape handling, no passwords, same-directory atomic replacement, no-op write avoidance, legacy reads/writes retained. Native reads fall back explicitly to the existing loader on incompatible data. Native save and Windows checks are opt-in.
- [x] Source: Rust wrapper reuses server private ACL implementation, preserving original candidate-directory policy. Native local listener check uses bounded fixed OS query, exact IPv4 loopback + single PID match, no fallback bypass on failure; integrated into existing startup, prelaunch and monitoring gates. PowerShell remains the OS adapter. Added synthetic preference and Windows listener checks in package smoke.
- [ ] L3 native HTTP transport and native client supervision/GUI still pending; Windows exclusive socket protection must not be weakened. No live operator test requested until feature parity. Build 43 and Rust 46 were still running when checked before this change.

### L2.2 / L3.3 native client lifecycle and log access

- [x] Source: optional native owned-client supervisor with bounded credential frame on stdin (not supervisor argv, settings or logs), pinned 3720952 directory/start.ini checks, fixed loopback flags/environment, exact manifest comparison in existing GUI, and actual client PID/exit status. Existing verified client and resource checks remain mandatory; listener loss requests termination only of the owned client. EOF on launcher loss has the same safety behavior. Server and bots still stop cooperatively. No native game client launched in CI.
- [x] Source: native bounded log tail for future standalone UI; retain efficient existing in-process Python log view until migrated. Fixture checks normal client exit, owned child termination, pinned manifest policy and native log tail.
- [ ] Full client verification/patcher, native HTTP exclusive listener, native GUI and ordered whole-session crash shutdown pending. No external crates or unsafe code introduced. Live acceptance deferred until consolidated feature migration. Windows port remains baseline 5063de7.

### L3.4 / L4 foundation — native HTTP engine and session state

- [x] Source: bounded dependency-free native portrait HTTP response engine, exact numeric route parsing, GET/HEAD, local NPC and owned-player image lookup, duplicate exclusion via existing index, bounded on-request signature validation, missing/malformed request handling, no arbitrary filesystem paths. Transport-free fixture exercises response bytes without opening a listener. Do not switch the live listener until Windows exclusive socket binding has equivalent protection.
- [x] Source: native session shutdown ordering policy (client closure, cooperative bot stop/wait, cooperative server stop/wait, portrait stop), exhaustive 64-state unit test and package sequence fixture. The legacy GUI still owns the actual session orchestration; this is a reusable policy, not an integrated supervisor or full GUI.
- [x] CI: do not cancel active Rust preview builds on new Rust commits; newer pending jobs may supersede pending ones. Windows port retains prior concurrency policy. Shared server baseline unchanged.
- [ ] L3 native exclusive HTTP transport, integrated session controller, native GUI, full client setup/verification migration and consolidated acceptance. No live test requested yet.

### L4.1 dark feature-complete transitional GUI

- [x] Source: dark Windows launcher with consistent high-contrast palette, five labeled tabs (Play & server, Client setup, Bots & admin, Portraits, Runtime & diagnostics), always-visible session status, log switcher and progress. Preserve every current command callback and guard; all 36 existing page controls included, plus persistent log controls. Carbon.io remains disabled pending verified setting. Native experimental switches remain available. No new dependencies or unsafe code.
- [x] Source: actual Tk GUI construction smoke in native packaged test, verifies each tab/control ancestry and disabled initial states, no game processes, no preference reads or writes in UI smoke. No visual or live acceptance claimed.
- [ ] Native Rust window renderer: repository forbids unsafe code and requires explicit owner decision and audited allowlist for any external GUI crate. Current dark GUI uses Tk only as a transitional renderer over Rust components; no Python-free GUI claim. Choose audited native GUI dependency or qualified OS adapter in later phase. Integrated runtime and exclusive HTTP transport still pending. Build 48 running, 49 pending at start; branch baseline unchanged.

### L4.2 — build regression repair and integrated session stop

- [x] Source repair: Build 48 failed `game_clock::clock::tests::every_time_source_is_sanctioned` on six raw sleeps and two raw monotonic reads in three launcher modules. Use existing `clock::wall_sleep` and `clock::wall` throughout; do not add exemptions or change game time. Branch 5063de7 baseline unchanged. Build 50 still running on earlier revision at start.
- [x] Source: dark GUI End session action uses existing owned process callbacks, waits for user to close client normally, stops/waits for bots, saves/stops server, releases portraits, and refuses new starts during the sequence. Cancel only cancels future steps (not requested stops). Native policy is compared with legacy reference in background on state changes, mismatch pauses and allows manual controls; stale result refused. Retain all earlier controls and fail-closed listener checks. No force-stop or automatic world reset. Ordered GUI-requested stop is not whole-session crash recovery.
- [x] Source: exhaustive 64-state Python/Rust policy comparison unit fixture, mismatch rejection, updated package smoke and dark GUI inventory for new control. Build/runtime acceptance pending; no live test requested until full migration.
- [ ] Native GUI renderer, exclusive native HTTP transport, standalone integrated supervisor, client preparation and full acceptance remain open.

### L4.3 persistent native portrait HTTP engine

- [x] Verified Build 51 (47501859911): success; validated preview artifact 15925153260. Build 50 cancelled. Windows port 5063de7 remains shared baseline.
- [x] Source: persistent Rust portrait response worker behind existing exclusive loopback socket. Reuses selected-world index once, validates keys and relative paths, bounded request/response frames, rechecks images per request, EOF shutdown, timeout and failure fallback before writing response. GUI shows engine status. No per-image process or scan; no world writes or credentials.
- [x] Source: package fixture for real HTTP NPC/player GET, HEAD, missing ID, mutation, exclusive port, worker reuse, failure fallback and EOF. Rust frame bounds test. CI pending; no in-game rendering or benchmark claim.
- [ ] Fully native exclusive socket, standalone integrated runtime, native GUI renderer and client preparation migration. Preserve current Python fallback until qualified. Consolidated acceptance deferred.

### L4.4 integrated native runtime controller

- [x] Source: optional single Rust session owner for actual server/bot/client handles. Fixed managed server/bot plans and verified client launch remain in place; bounded private command frames, actual PID/exit events and owned handle stops. GUI uses compatible child proxies and existing preflight. On control EOF, controller closes its own client, cooperatively stops/waits for bots, then server; server stop rejected while client/bot active. No force-kill for server/bot. Unexpected controller loss reports unconfirmed exits rather than asserting save success. Portrait adapter remains separately owned by GUI. Existing independent supervisors and Python fallback retained.
- [x] Source: integrated real-child synthetic fixture for PID separation, out-of-order refusal, pipe-loss drain and stop markers; frame bounds test. No proprietary game launched. Build 52 still in progress at start; shared Windows port unchanged.
- [ ] Final native GUI toolkit/renderer, exclusive socket binding, native setup verification, integrated live acceptance and resource benchmarks. 100% requires these gates; source completion is not acceptance.

### L4.5 native readiness and controller recovery hardening

- [x] Source: native readiness command verifies game listener owner, optional admin listener, bounded existing native greeting probe and post-probe ownership. GUI native verification selects this path without bypass fallback. Integrated real child starts check ownership again.
- [x] Source: controller observes pipe loss before queued starts, limits cooperative stop retry frequency, handles rejected stop events without sticking in saving/stopping, and locks new sessions and maintenance if child exits are unconfirmed. No forced game server or bot termination. Requires operator process verification before reopening after uncertain exit.
- [x] Source: readiness refusal, stop acknowledgement race and clean-drain tests. CI pending. Shared Windows port remains 5063de7.
- [ ] Native renderer and exclusive socket require an approved audited GUI/Windows API dependency or qualified OS adapter under AGENTS.md; no new crates or unsafe code introduced. Client preparation and content provenance verification remain Python. Full feature parity, benchmarks and consolidated native gameplay acceptance remain open. Do not mark unverified phases complete.

### L5.1 native pinned content integrity

- [x] Source: read-only Rust bundle verifier with streaming SHA-256 (standard vectors), pinned build and full bundle checks, bounded TSV parsing, core sections, exact row counts/file digests, data_hash, extractor fingerprint and authored inputs; refuses duplicates, redirected paths and interrupted preparation. Optional native verification path replaces legacy bundle file verification at server startup; selected-client provenance and patch verification still mandatory in Python. No writes or cache bypass.
- [x] Source: synthetic native package parity fixture using hashlib, mutated data, authored inputs, extractor, duplicate paths, traversal and pending marker; native failure cannot silently fall back. Windows CI pending. Branch baseline unchanged.
- [ ] Native selected-client resource provenance, exact patch verification and setup/restore tools; native GUI renderer and exclusive socket remain dependency-policy gates. Full feature parity and consolidated live acceptance/benchmarks outstanding. Do not claim 100%.

### L5.2 native client source provenance and latest-build CI

- [x] Source: native full bundle + client provenance startup check and native source-only prelaunch check. Validate separate pinned client, code.ccp SHA-256 provenance, legacy unpacked bytecode MD5 (streamed, standard vectors), recorded resource index digests and required cache files; reject missing provenance, duplicate records, missing resources and redirected paths. Native checks replace Python source verification only when experimental native verification is selected. Existing exact canonical patch/prefs verifier and setup/extract/restore still required; not full cache hashing.
- [x] Source: independent hashlib fixture verifies both startup and prelaunch modes, archive/bytecode mutations, missing provenance/cache, duplicate index and traversal. CI pending.
- [x] Restore branch-scoped cancel-in-progress at owner request. New cumulative run should supersede active and queued earlier revisions; verify actual run status rather than claiming direct cancel. Completed build 51 retained, Windows port baseline unchanged.
- [ ] Native GUI toolkit and exclusive socket, exact canonical client patch/prefs verifier and setup/extraction integration, parity/benchmarks and final acceptance remain open. No new crates or unsafe code. Do not claim full completion.

### L5.3 native prepared-client files and canonical archive verification

- [x] Source: pinned compiled client manifest, exact SHA-256 verification of five non-archive prepared targets and every original backup, canonical code.ccp verification using existing eve-inflate (bounded zlib, local/central header checks, CRC, zero slot padding, raw hashes, canonical range hashing). Native full resource index file-size verification. Native launch path uses these read-only gates and existing separate prefs/CACHEFOLDER checks; no patching or restore changed. Legacy full verifier remains available. No new dependencies or unsafe code.
- [x] Source: synthetic zlib compression-level canonical parity, corruption refusal and native-gate failure test. CI pending. Keep latest-only branch concurrency per owner; build 56 running at start, cumulative update supersedes it. Windows port baseline unchanged.
- [ ] Native prefs/CACHEFOLDER verification, prepare/repair/restore, content extraction integration, native GUI and exclusive socket adapter, benchmark and final acceptance remain open. Native GUI/Windows API dependency must be explicitly owner-approved and audited per AGENTS.md. No 100% claim.

### L5.4 complete native read-only normal-play launch verification

- [x] Source: exact required/forbidden client prefs verification over the selected drive-letter profile and all matching settings directories; bounded reads, duplicates refused, no changes. Read-only fixed Windows PowerShell registry adapter for CACHEFOLDER (String/ExpandString only, canonical target match, bounded timeout). Compiled launch JSON returned only after full native pinned files/backups/resources/prefs/cache verification. Native GUI play path no longer invokes the Python patcher for verification or launch-env; Python GUI still present and setup/repair/restore/extract still legacy. No new crates or unsafe code.
- [x] Source: native settings/paths fixtures, read-only unchanged timestamp check, exact launch policy test, no real registry mutation or game process. CI pending; previous build 57 still running at start. Latest-only branch concurrency preserved. Stable port baseline unchanged.
- [ ] Native setup/repair/restore and content extraction integration, fully native dark GUI, exclusive native socket, consolidated acceptance and benchmarks. Registry adapter uses Windows PowerShell, not a native FFI call. GUI and socket migration remain subject to explicit audited dependency policy or qualified OS adapter. No 100% claim.

### L5.5 native maintenance plan and original-file restoration

- [x] Source: read-only native stock/prepared classification of every pinned target and original backup, reject unknown files, corrupted/missing backups and stale staging paths. Native restore stages all verified original files with bounded streaming copy/hash and create_new before any replacement, rechecks files and local ports, replaces directory entries, never edits original backups, avoids rewriting stock files. Explicit closed-process and copy-write consent mandatory. Existing GUI hard-link guard remains in setup. Multi-file rename is not a global transaction; interrupted restores may be partially committed and must be planned again. No new patch transforms or registry writes in Rust.
- [x] Source: optional native maintenance path in existing dark GUI; native Plan preflight, native Verify (full launch and bundle gates), native restore files followed by existing receipt-aware preference and registry restoration. Prepare still uses original patcher and extractor after native plan. Native failure blocks later steps. Legacy option remains. Synthetic unit tests exercise backup refusal, staged cleanup, idempotence, unchanged original backups and existing preference/cache dispatch. CI pending; latest-only policy retained, stable port baseline unchanged.
- [ ] Fully native GUI, exclusive socket, native preparation/patch transforms and content extraction, native prefs/cache mutation receipts, benchmarks and final parity/acceptance. No claim of 100% or validated real client restoration yet.

### L5.6 native inert archive extraction and parity repair

- [x] Source: optional Rust unpacker of the pinned local ZIP_STORED/zlib bytecode archive. Fresh disposable stage only; bounded inventory, entry and total sizes; CRC, local/central header consistency, Windows path aliases, reserved names, link and collision refusal. Last case-insensitive duplicate wins. ASCII filenames only in native mode (unsupported names refuse; legacy extractor remains selectable). Never executes unpacked code. Existing Python orchestrator holds preparation lock, checks before/after archive SHA-256 and publishes only on success.
- [x] Source: native option in Rebuild content and Prepare/repair; retains existing domain extraction and provenance publication. Restored legacy domain-specific section checks for native Verify, which previously only checked hashes. Native restoration remains optional and separately consented.
- [x] Source: synthetic extraction fixtures and updated setup tests; Windows CI pending. Latest-only CI policy retained. No new crates, world changes or extracted client data in repository.
- [ ] Native GUI and exclusive socket, native patch generation and settings mutation, full content section extraction, final cumulative CI, resource benchmarks and acceptance. Source changes after Build 52 are not yet fully verified; no 100% claim.

### L5.7 cumulative qualification and reliability

- [x] Build 60 (47508151204) failed only the reported targeted clock-policy gate: maintenance raw socket timeout was not sanctioned. Type check and Python tooling succeeded. Route the bounded socket operation through the real-time clock seam; do not remove a test or weaken game-clock policy. No change to game simulation timing.
- [x] Source: run clock-policy check early, execute all native launcher unit tests before longer simulation tests, and record separate mandatory native unit and executable smoke receipts for preview/full ZIP packaging. Existing targeted/full/server gates retained. Malformed integrated command drain smoke added.
- [x] Source: integrated command queue now refuses overflow instead of blocking reader; guard in-flight Play and readiness callbacks during recovery/end-session; prevent content maintenance while portrait service is active. Restore full Verify's pending-marker recovery order before native integrity check.
- [x] Cumulative Windows native preview Build 61 (47509146819), commit 2685df7, succeeded. This is preview qualification, not full native GUI or live gameplay acceptance. Latest-only branch policy unchanged.
- [ ] Native GUI renderer, exclusive socket, native patch generation/prefs/cache mutation, content domain extraction and final benchmarks/live acceptance remain open.

### L5.8 native readiness and cancellation efficiency

- [x] Source: batch game/dashboard ownership validation into one bounded fixed Windows OS query per readiness pass, and revalidate both required ports after the greeting. Exact loopback, one listener per requested port and PID checks remain mandatory. No native dependency additions.
- [x] Source: cancel the owned read-only listener query promptly on control-pipe loss before starting a bot or client; existing cooperative shutdown order remains unchanged.
- [x] Source: Windows unit and executable smoke coverage for invalid/cancelled requests, single and dual port validation, wrong PID and missing dashboard. CI pending; retain Build 61 as the last verified preview until the new run completes.
- [ ] Native GUI/exclusive socket remain approval and audited dependency/adapter gates. Native setup transforms and content domain migration, cumulative qualification, benchmarks and actual client acceptance remain open.

### L5.9 client preparation qualification gates

- [x] Source: native read-only preference preflight for Plan/Prepare, before cache registry changes or patch writes. Missing/incorrect required values may be repaired by the existing receipt-aware patcher; duplicate required or forbidden keys refuse before mutation. Missing profile directories are not created by the plan. Existing exact manifest and redirected-path guards remain.
- [x] Source: native post-apply preference and CACHEFOLDER check before content extraction; full native bundle/source gate after content publication before reporting success. Avoid repeating the complete resource inventory in the settings-only gate. Python remains the patch writer and receipt owner.
- [x] Source: synthetic Rust preference-plan tests and Python setup ordering/refusal tests. New qualification pending; no real client accessed. No dependency additions or new patch transforms.
- [ ] Combined test release: passing current Windows preview with mandatory launcher unit/executable/server/control smoke and artifact receipts; setup Plan/Prepare/Verify/Restore against a separate pinned 3720952 copy, new and existing profiles, cache restoration, local login/admin, bots, agency/mission checks and save/restart. Native GUI and exclusive socket remain dependency-policy gates for a Python-free release, not blockers to a transitional hybrid test. Benchmark CPU/RAM/SSD and complete live acceptance before claiming completion.

### L6.1 native preference transform and parity

- [x] Source: bounded native preference byte transformation, preserving unrelated bytes and line endings, with duplicate/forbidden-key refusal and no-op idempotence. Optional pinned Windows Prepare invokes it through the existing patcher and compares exact output with legacy policy before writes. No original client data in repository.
- [x] Source: precompute native preference changes before patch file writes, refuse linked or occupied preference destinations/receipt/temp paths and detect changed input before publication. Existing Python prior-value receipt and atomic writer remain responsible for mutation and revert; this is not full Rust receipt ownership. No registry writer changes.
- [x] Source: Rust unit and packaged synthetic parity fixture, plus setup argument regression. CI and actual client acceptance pending. No new crates, no stable branch changes.
- [ ] Native binary/archive patch generation, full native receipt-aware preferences/cache mutation and recovery, native domain content extraction, GUI/exclusive socket dependency gates, benchmarks and cumulative acceptance remain open.

### L7.1 Windows desktop renderer foundation (parallel with L6)

- [x] Build 64 (47511935158), d4dac9a, completed successfully.
- [x] Source: separate Python-free Windows desktop preview, Rust entrypoint and fixed WinForms adapter; dark five-tab layout, client/portrait preferences, read-only native Plan/Verify and content verification, bounded log tail. Async operation queue with fail-closed sequencing. No game processes, credentials or client writes in this preview. No new crates or unsafe code.
- [x] Source: real control-construction and argument encoding smoke added to mandatory native launcher smoke. Existing Launch.cmd remains unchanged; Launch-Native.cmd is experimental. CI pending.
- [ ] Integrate live session, bot/dashboard and portrait controls; native patch writes/restore and domain extraction parity. PowerShell/.NET renderer is not a pure Rust widget toolkit. Full package still needs Python. Final acceptance pending.

### L7.2 desktop solo server ownership and responsiveness

- [x] Source: desktop production solo server start with pinned manifest and full native bundle/source preflight, closed port checks, validated session identifier and managed marker/log paths. Rust integrated supervisor remains sole process owner. GUI EOF requests cooperative shutdown; no force-stop of server. Readiness via native owned-listener and greeting probe; explicit recovery state on unconfirmed/nonzero server exit.
- [x] Source: load remembered folders on first show, disable incompatible controls during a session, show bounded server log only on metadata change, stop UI timer while idle, 500 ms active session polling and five-second readiness backoff. No extra crates or Python in these desktop actions.
- [x] Source: invalid identifier path/refusal unit and executable fixture; existing synthetic session lifecycle tests retained. Build 65 still in progress at development start; new cumulative qualification pending. No real server/client run performed by the new GUI.
- [ ] Client login, developer/production admin, bots, portrait runtime, native patch write/restore and extraction parity remain outstanding. Measure CPU/RAM/SSD before declaring performance targets met.

### L7.3 desktop repair and client launch

- [x] Build 66 failed at the new PowerShell desktop smoke: duplicated event-handler fragments broke regex literals and parsing. Rust build and other listed native executable fixtures passed. Reconstructed a single handler and added Windows PowerShell parser/control construction before expensive compilation, plus duplicate handler guard.
- [x] Source: desktop client login and owned-client close controls, masked password cleared after use, private bounded session frame, no credential logging or preference persistence. Rust session verifies selected directory, pinned files/resources/preferences/cache and listener ownership before desktop client spawn. Legacy session behavior retained.
- [ ] CI qualification pending; no real client or gameplay tested. Production administration/dev/bots/portrait integration, full native patch writer/content extraction, and benchmarks still open.

### L7.4 desktop administration and local builds

- [x] Build 67 (47516616681), a797a7c, passed including the repaired desktop smoke.
- [x] Source: solo, production admin and separate developer world selection; native private ACL-checked control directory, owned bot start/stop and verified loopback dashboard. GUI locks mode during a session. Production worker policy preserved. Server session elapsed and working-set MiB sampled every five seconds only while active. No new dependency.
- [x] Source: Build-From-Source.cmd and PowerShell entrypoint for pinned MSVC, audited registry staging/reuse, low job count, targeted/preview/qualification modes and optional receipt-gated ZIP. Build-time Python remains necessary for existing qualification and packaging. Desktop runtime actions above do not use Python.
- [ ] CI and live operator tests pending. Portrait runtime, native patcher mutation/receipts/cache and semantic content extraction remain outstanding; full Python-free setup not yet achieved.

### L7.5 Windows guided build bootstrap and native file restore

- [x] Source: Setup-Build.cmd / Setup-Build.ps1 checks x64 Windows 11, Git, Python/Tcl/Tk, pinned Rust MSVC, actual compile/link/run, audited crate registry and pinned content wheel probe. Optional individually confirmed winget installs and rustup toolchain installation; existing VS installation guided modification. Explicit GitHub artifact download or local registry staging with digest verification. No execution policy bypass, forced reboot, global Python installs or Docker. Build-From-Source -Setup integrates the wizard and -CheckOnly runs actual prerequisite probes.
- [x] Source: native desktop original-file restore with explicit closed-process/offline-copy consent, read-only preflight, retained backups, no forced timeout during mutation. Full preference/cache restoration and client preparation remain separate.
- [x] Source: mandatory setup parser and required package files. CI and real fresh Windows install acceptance pending; Build 68 was running when this work began.

### L7.6 desktop session monitoring, portrait coverage and native binary generation

- [x] Source: server/bot/client working-set and normalized CPU sampling every five seconds while active, separate bounded server/bot log selection and clipboard action, periodic owned-listener check and refusal of new play/admin actions on failed verification. No idle polling.
- [x] Source: read-only native portrait coverage counts in desktop for selected stopped production/developer world. Actual exclusive HTTP listener integration remains pending.
- [x] Source: pinned native binary transform for four binary files; whole-file stock/result and local window hashes verified in memory; no file publication. Desktop dry-run, CLI output and synthetic gate/refusal tests. INI/archive generation, transaction writes, registry and full extraction remain open.
- [ ] CI and real Windows/gameplay qualification pending. Bot/dashboard actions use existing server web UI; embedded configuration and portrait transport parity remain incomplete.

### L7.7 optional native portrait transport and full file generation dry run

- [x] Source: Rust roster-indexed persistent portrait worker behind fixed exclusive Windows loopback .NET socket adapter (8091), bounded sequential request/reply, startup readiness, optional failure fallback, session-owned EOF shutdown. Desktop opt-in and status. No image copying, no external crate or unsafe Rust. Native Windows transport fixture and live client binding still needed.
- [x] Source: pinned INI transform and native CCP archive generation using existing Rust deflate/inflate engine, verified stock/member/canonical hashes and slot limits. Fixed overlapping binary window handling; exact whole-file hash remains mandatory. No publication; compression fit against actual pinned client not yet measured. Refuse rather than enlarge slots.
- [ ] Safe transactional file application, native preference/registry recovery, embedded bot configuration and full gameplay testing remain open. Build 70 was in progress when development began.

- [x] Added Windows synthetic desktop portrait transport smoke (exclusive port, GET/HEAD/404 and EOF shutdown); execution pending CI.

### L7.8 build 71 repair and embedded bot/admin controls

- [x] Build 71 failed at cargo check --all-targets, E0596 in the synthetic client_patch test: mutable borrow of a byte-string reference. Replaced with an owned mutable array and assert refusal leaves it unchanged. No test removed.
- [x] Source: Rust authenticated fixed-loopback desktop admin bridge, private ACL check before token read, owned listener checks, response cap and timeout, production/developer action validation. GUI status, save, list, spawn, restart (production), pause/resume and selected-group despawn. Developer role, side, count, skills, ship and optional system fields; no credentials in GUI or argv. Existing server action policy retained. Tests added for invalid actions and initial controls.
- [ ] CI and actual live admin requests pending. Native transactional publication, preferences/cache recovery, semantic extraction, portrait live binding and performance qualification remain open.

### L7.9 build 72 repair and native file publication

- [x] Build 72 compilation passed, then clock lint rejected two raw socket timeout calls and portrait channel timeout. Moved bounded real-time operations into approved clock abstraction, preserving timeout values and lint.
- [x] Source: native resumable pinned-file transaction with OS lock, preflight of all stock/prepared and backup states, staged outputs, verified original backup publication, per-file atomic replacement, valid-stage reuse and unknown-stage refusal. Desktop prepare/resume action runs file, settings and content verification afterward. This does not create missing settings or extract content; full one-click preparation still pending. Native compressor actual slot fit and Windows publication not yet qualified.

- [x] Source: one saved non-secret bot preset per world mode, portrait listener ownership health check and browser preview by numeric ID, stopped-world hashed snapshots and verified restore with safety snapshot, bounded log inventory, explicit lossless archive and drive space report. No scheduled deletion. World snapshot covers world.dat only. CI and live testing pending.
- [ ] Settings/cache mutation and recovery, content extraction and embedded image preview still outstanding.

### L7.10 completion focus / build 73 repair

- [x] Build 73 E0425: previous helper insertion matched the method-level wall_system comment inside impl Slot; move both helpers to module scope before module-level wall_system. Retain clock lint and bounded durations.
- [x] Source: native offline profile receipt transaction, prepares selected settings only, original and prepared hashes, no-op if already correct, recovery from complete staging, restore only unchanged owned values (whole-file comparison), refuses legacy receipts or external edits. Added tests and GUI preparation chain/restore button. Registry and semantic content extraction remain separate; no claim of full one-click preparation.
- [x] Source: targeted diagnostics on file, preferences, registry or bundle failure; remove normal redundant backup-stage hardlink after exclusive original publication. CI and Windows live mutation qualification pending.

### L7.11 — portrait transport repair and native cache preparation

- [x] Build 74: cargo check, clock lint, 53 launcher tests, targeted integration and release compile passed. Final Windows desktop portrait GET/HEAD smoke failed with RemoteDisconnected. Old adapter swallowed per-connection exceptions; exact internal exception was not captured. Replace ambiguous PowerShell binary I/O with typed .NET exclusive loopback bridge, bounded frame exchange, EOF handling and diagnostics. Existing Rust HTTP routing unchanged. Preserve smoke and add fragmented request.
- [x] Source: fixed current-user CACHEFOLDER apply/restore adapter, independent consent, exclusive local lock, bounded original receipt, exact compare-before-write/restore, preserve external edits, no Python. Legacy receipts refuse; synthetic receipt test does not touch registry. Native prepare chain includes cache configuration. No actual Windows registry mutation tested yet.
- [ ] CI, live client archive slot fit, semantic extraction, legacy receipt interoperability, complete server backup and actual gameplay qualification remain open.

### L7.12 — framed transport startup, legacy compatibility and recovery bounds

- [x] Build 75 release and earlier native tests passed; new Windows adapter failed because Rust received an out-of-bounds frame, then closed its worker. The leading source-level diagnosis is the .NET redirected StreamWriter encoding preamble; exact bytes were not logged. Roster worker now requires a bounded version-2 binary handshake before listener publication, permits one UTF-8 BOM only at that initial boundary, keeps later frames strict, and reports invalid numeric lengths. Add direct roster-process tests with/without BOM and retain HTTP/exclusive/fragmented smoke. Session control receives the same first-frame-only protection; no credential logging.
- [x] Existing correct legacy-prepared preferences and CACHEFOLDER can be reused without modifying the legacy receipts. Native restore still refuses legacy receipts; mixed receipt ownership refuses. Added native preference operation lock and 64 MiB plan memory cap. Preserve the existing private control directory if present, use Python-compatible ASCII local path identity for new controls, refuse ambiguous dual directories and non-ASCII path rather than create parallel state.
- [x] Periodic portrait listener ownership check while running, no idle polling. Source only; build 76 pending. Semantic extraction, legacy restore migration, real client patch/registry acceptance, full backups and runtime benchmarking still pending.

### L7.13 — validated baseline and legacy recovery completion

- [x] Build 76 completed successfully, including the Windows desktop portrait transport smoke, packaging, extracted-package verification and preview artifact upload. This was preview qualification, not full release or live client acceptance.
- [x] Source: supported legacy preference receipt parsing and per-owned-key restoration with unrelated lines preserved, conflict refusal and resumable validated stage; native and legacy receipt mixing refuses. Supported legacy CACHEFOLDER receipt restoration with exact schema, target check, prior type/value preservation and compare-before-write; synthetic receipt fixture. Live registry acceptance pending.
- [x] Source: configurable stopped-server log retention plan and explicit lossless archival by age and minimum newest count per role. No deletion or scheduler; archive remains on same disk. CI pending.
- [ ] Semantic content extraction, private-state backup/restore, live client acceptance, clean machine installation and performance measurements remain open.

- [x] Source: paired world/private snapshot and independent matching-world private restore. Allowlisted persistent accounts.tsv, bots.tsv and admin.token remain in separate ACL-verified local profile directories, with hash receipt, control lease, explicit consent and safety snapshot. Transient link credentials/status excluded and regenerated. Restore requires the matching world hash; this is not a single atomic world/private transaction or cross-machine migration. CI and live restoration pending.

- [x] Source: first native semantic taxonomy reader for the pinned cFSD groups/categories layouts, streaming resource-index lookup, size/MD5 check, checked offsets/row counts/key modulo/repeated IDs, cross-reference validation and local TSV staging only. Synthetic corruption/bounds tests; live parity pending. Localization, dogma, classic FSD, other readers and complete bundle publication remain open.
- [x] Source: read-only Windows CPU/working-set/process transfer benchmark with explicit PID and identity checks, optional logical-drive throughput sampling, packaged tool and synthetic CI process-counter smoke. No real gameplay or physical SSD measurement claimed.
- [ ] Clean Windows 11 installation and live acceptance require operator's actual machine and owned client. See acceptance checklist in guide. Preview CI is not full release qualification.

### L7.14 — maintenance diagnostics and industrial desktop

- [x] Source: Windows maintenance checks use the OS TCP listener table rather than 400ms loopback connection attempts. Check all bound addresses for the four fixed ports, fail closed on uncertain results, report occupied ports. No firewall changes or process killing. Synthetic status classification test added; Windows qualification pending.

- [x] Source: industrial six-tab WinForms redesign, responsive two-column actions, approved orbital emblem cropped into a compact ICO, tagline, contextual recovery panel, wrapped CRLF logs and operation feedback. Existing handlers/mode gates retained. No browser runtime or animation. Windows CI and DPI/live usability qualification pending.

- [x] Source: extend native cFSD taxonomy preview with type IDs, group links, name message IDs, optional published/volume/capacity/mass/portion fields; validate type/group closure and presence bits, reject non-finite scalars. Parse one resource at a time and record output SHA-256 plus input MD5 in version-2 staging receipt. Synthetic tests only. Localization, dogma and complete runtime bundle generation remain outstanding.

### L7.15 — least-complete systems first

- [x] Build 81 passed Windows development preview, package/extracted package validation and artifact upload. Full release qualification was not run.
- [x] Source: native dogma preview reads the pinned attribute category/unit/attribute/effect tables, effect modifiers, per-type attributes/effects and nested required skill dictionaries. Bounded arena pointers, presence bits, numeric checks, reference closure and required-skill parity against typedogma. One raw resource at a time; separate pending staging then verified receipt/publication. Synthetic bounds and schema tests added. No live client bytes or runtime bundle replacement.
- [ ] Localization protocol-0 reader, classic FSD and full content assembly/parity remain open. Next address these before expanding features. Native patch/registry/live gameplay, complete recovery and clean-machine/performance acceptance remain operator qualification gates.

- [x] Source: data-only bounded protocol-0 English localization decoder, pinned index size/MD5 verification, escaped text TSV and versioned receipt. Supports inert scalar/container/memo opcodes; rejects globals, reducers, persistence and binary protocols, duplicate message IDs and unexpected root/language/tuple shape. No token evaluation. Synthetic tests for escaped text, Unicode, memo aliasing and executable opcode refusal. Actual corpus and native type-name join/parity remain outstanding.

### L7.16 — operator-confirmed reuse and dark workspace

- [x] Operator log (2026-12-05): already-prepared build 3720952, six original backups, 126919 indexed local resource records, one existing preference profile (0 changes), legacy CACHEFOLDER reuse, provenance verification, and native taxonomy of 1633 groups/48 categories/53941 types passed. Dry run found all files already prepared, not a stock-generation qualification. Restoration and full content generation remain open.
- [x] Source: replace light-bordered native TabControl with six-button dark panel navigation, theme all authored fields including nested bot inputs and owner-drawn dropdowns, remove log/inspector borders. Preserve mode/ownership gates, confirmation dialogs and all existing actions. OS-rendered titlebar, scrollbar controls and dialogs may retain Windows theme. CI/DPI visual acceptance pending.

- [x] Source: native localized taxonomy join reads only requested message IDs from the verified English corpus, joins category/group/type keys, escapes text, reports explicit missing names, and stages source pins plus output digests. Taxonomy and localized previews use pending directories until complete. Existing runtime bundle not replaced. Synthetic join test; actual corpus qualification, classic FSD, dogma/skill runtime assembly and full parity remain open.

### L7.17 — embedded classic FSD decoder

- [x] Source: native classic embedded protocol-0 schema compiler with symbolic OrderedDict, scalar/enum/vector/union/list/object/primary integer dictionary decoding, checked footer and relative offsets, optional fields and defaults, depth/row/output caps. Preview the solar-system content and asteroid count tables into separate JSONL staging with source MD5 and output digest. No Python, no executable reducers, no runtime publication. Synthetic tests. Live embedded-schema parity remains unverified.
- [ ] External YAML schemas, non-integer and secondary indexes, SQLite-backed static resources, remaining content section transforms and complete runtime publication. Legacy preparation remains required for fresh content. No final native default until acceptance.

- [x] Source: read-only regeneration of all six stock originals from verified .eveoffline-orig backups, including native compressor slot/canonical archive verification; no stock/live publication. Added native conversion readiness check for existing prepared files, settings and all listed runtime content bytes plus provenance. New GUI sequential semantic preview pipeline; never replaces runtime content. Operator-only independent Python parity harness compares actual raw English messages, type attributes/effects/skills and classic primary rows with existing readers; reports counts only. Synthetic comparator smoke. Real client tests pending. No change to default Launch.cmd.

- [x] Source: first runtime-format section assembler (`types/skills.tsv`), joins published category-16 types, selected English names, three skill dogma stats/defaults and cross-checked prerequisite dictionaries. Separate staged output and source-pin receipt. Independent parity harness now compares actual runtime skill rows with tools/skills.py (numeric semantic equality, not identical comment/float formatting). Synthetic row fixture. No live content replacement. Other runtime sections and final native manifest/publication remain outstanding.

### L7.18 — classic sidecar schema migration

- [x] Build 84 passed registry and Windows jobs. Source: bounded restricted optimized YAML schema parser (block/flow mappings, flow lists, scalar values, backward anchors/aliases), compiled by existing classic decoder. Added regions/constellations/systems sidecar previews and independent parity comparisons. Source/sidecar MD5s and output SHA-256 recorded. Synthetic tests; actual client parity pending. Other sidecars, secondary indexes, SQLite resources and full runtime assembly remain open.

- [x] Source: native runtime-format typedata assembler, selected groups/categories transcribed from existing tools/typedata.py, physical fields including radius, per-type dogma attributes/effects/default, attribute metadata, effect definitions and modifier rows. Bounded output, source pins, separate stage, independent semantic parity check and synthetic row test. Both runtime types and skills now have preview writers; live parity and full bundle assembly remain open.

### L7.19 — native universe runtime projection

- [x] Build 85 passed registry and Windows jobs. Source: six runtime-format universe files (regions, constellations, systems, centers, system effects, celestials), borrowing classic fields rather than constructing a whole decoded tree, resolving English message IDs, ownership factions, type radii and gate destinations. Source pin receipt, output digests and local semantic parity harness. Synthetic projection fixture. Live corpus parity remains outstanding; docking locators and complete bundle publication not implemented.

- [x] Source: native runtime-format asteroid belts and planetary industry sections. Belt IDs and global ordinals from classic counts, selected ore dogma defaults/overrides; PI pin attributes, schematics and nested input/output dictionaries, resource distributions, commodities and customs taxes. One resource at a time for selected dogma attributes; output staging and independent semantic comparisons. These are complete section-format writers, not qualified publication. Native docking locators, secondary indexes/remaining readers and runtime manifest integration remain open.

- [x] Source: finish the seven-file native universe projection with docking locator geometry (type graphic IDs, graphic-location references, directional locator lists and model-space vectors), source-pin consistency check and independent parity coverage. All four built-in content sections now have runtime-format preview writers (universe, belts, types, planets). Additional registered sections, secondary FSD indexes, remaining resource formats, manifest/publication and live parity are not complete. No active content overwritten.

- [x] Source: one-command native built-in content staging pipeline, consolidates eleven files from five stages representing the four built-in sections. Strict receipt/file/row/hash validation and resource pin consistency; rehash actual cache bytes and copy-verify into a fresh stage. Separate native-only inventory (not MANIFEST.tsv) explicitly blocks publication. No active content replacement. Synthetic inventory fixture; CI and actual client parity pending. Full registered-section coverage and native manifest publication remain open.

### L7.20 registered section migration

- [x] Build 86 passed registry and Windows jobs. Source: native wallet entry names with arithmetic-run guard, deployable group base-row selection and skill injector item data, moon beacons with coordinate-frame validation and Metenox component fields. Five runtime-format files from three registered sections, with pinned source receipts and independent parity comparison. Local stage only; CI and real-client parity pending. Other registered sections and full publication remain outstanding.

- [x] Source: bounded read-only standalone SQLite rowid B-tree/cache decoder (header, page size, varints, serial types, overflow chains, cache column order, duplicate keys); strict bounded JSON projection. Native SKIN license and hull files with category and referential validation. Four registered sections and seven files now staged together; independent parity harness includes skins. No SQL engine, writes, new dependencies or journal replay. Other SQLite cache projections and actual corpus acceptance remain outstanding.

- [x] Source: named integer-key classic secondary index schema/lookup/footers with bounded value offsets, separate secondary JSONL and parity comparison; remaining sidecars jumps, dialogs and faction ownership list exposed as separate extraction action. Synthetic index fixture. Non-integer dictionary keys and actual sidecar layouts still require qualification; unsupported layouts refuse. Consolidated core stage expanded from 11 to 18 verified files (four built-in and four selected registered sections). Publication remains blocked.

### L7.21 — SQLite industry and combat content

- [x] Build 87 passed registry and Windows jobs. Source: retain typed JSON text/numbers and expose bounded object/list/optional-value access. Native fighters abilities and slots, warfare buff collections and modifiers, blueprint activities/materials/products/skills and industry modifier sources/target filters. Seven additional runtime-format writers; integrated verified stage 25 files. Synthetic blueprint projection fixture and independent parity check. Economy pricing, station operations and map database remain outstanding, so econ is not yet complete. No active publication.

- [x] Source: six native types2 files (market, groups, inclusion/exclusion lists, materials/random materials, compression); pinned 3720952 counts guarded. Five foundational agent files (agents with corporation faction and station system join, schools, races/starter skills, bloodlines, epic arcs). Independent per-file parity tool. Stage inventory now 36 files. Race and epic-arc dictionary layouts need real corpus verification. Missions/messages, dungeon/NPC derivation, economy prices/stations and further registered sections remain outstanding. No active publication.

- [x] Source: mission definitions and message-slot tables, including canonical names, dungeon level/faction joins, courier volume levels, chain titles, rewards, standing maps and content tags. Bounded string-key message and numeric standing dictionary readers; refuse ambiguous standings rather than guessing. Synthetic chain fixture and independent parity. All seven files emitted by the current registered agents section now have native writers; real client acceptance, full dungeon/NPC systems and economy remain open. Consolidated inventory 38 files, publication blocked.

### L7.22 — live native server lifecycle and portrait stop diagnostics (2026-12-06)

- [x] Operator evidence: native launcher connected client 20000000001 / character 90000001, 156 post-handshake messages, no unknown tags; cooperative stop wrote world.dat, removed the owned stop file, zero remaining sessions and server exit 0. Sampled docked workload: 40 ticks/10s, zero over-budget/skipped ticks, max reported world lock occupancy 0.7%, no sampled periodic world-save writes. This qualifies the reported native server lifecycle only, not populated-world performance, clean install or fresh Python-free preparation.
- [x] Source: portrait adapter distinguishes cooperative cancellation from genuine timeout, suppresses expected shutdown-related transport failures only, reports fixed stage/exception type/HRESULT and socket code without paths or request data. Synthetic Windows smoke now closes the owned control pipe during a partial HTTP request and checks that no transport-failure diagnostic is produced; existing GET/HEAD/404, exclusive bind and fragmented header checks retained.
- [ ] CI and operator retest. The old IOException alone cannot identify the root cause or establish that a portrait was ever served. Verify READY, preview an owned local image, then stop; if failure persists capture the new stage/code. Native client image routing remains unqualified.
- [ ] Carbon.io: distinguish the in-client Carbon.io overlay from an external Windows console. Existing native process creation already uses CREATE_NO_WINDOW for the client supervisor; no verified pinned-client cosmetic setting yet. Do not disable networking or invent a client flag. Keep overlay control pending actual local evidence.
- [ ] Continue L7.21: complete outstanding NPC/dungeon and economy section projections, remaining registered sections, independent real-client parity, full verified MANIFEST.tsv and transactional publication; native stage remains non-publishable until all required files are verified. Preserve legacy preparation fallback and live-confirmed lifecycle.

- [ ] Request full development preview ZIP (not merely targeted checks) through the documented `windows-preview:` commit trigger. CI result and artifact not yet verified.

### L7.23 — dungeon resource conversion and native coverage audit (2026-12-06)

- [x] Build #92 (47630297685, 297322c) completed successfully in Windows preview mode; this validates the CI gates, not real portrait rendering or a live Windows shutdown retest.
- [x] Source: native dungeon ore/gas/ice resource table projection and nested room asteroid counts from classic resources. Match legacy security bands and strict greater-than-1% per-type belt distribution; unknown ore band remains special, empty list remains empty. Bounded staging, source/schema MD5 and output SHA-256, row counts and synthetic threshold/overflow fixtures. New separate desktop action, CLI and independent legacy parity harness. Consolidated inventory increased from 38 to 40 runtime-format files.
- [x] Source: read-only native writer coverage audit against the verified existing pinned full runtime manifest. Lists missing and extra filenames and matched count, with synthetic set-comparison test. No active runtime files changed. This is writer coverage only, not a release or publication gate.
- [ ] Next: complete dungeon definitions, rooms, objects, gates, spawns, archetypes and agents-in-space; NPC types, ownership and other derived NPC tables; station operations/map database/economy prices; remaining registered sections. Use coverage audit to prioritize exact missing files. Complete native manifest source/authored provenance and transactional publication only after real parity and complete required coverage.
- [ ] Native Windows compile/test/preview for L7.23; real client parity, portrait routing, exact Carbon.io cosmetic toggle, stock patch/interruption, private restore, preferences/registry and clean-install/performance qualification remain open. Preserve verified native lifecycle and existing legacy runtime bundle.

### L7.24 — build #101 repair and dungeon geometry migration (2026-12-06)

- [x] Build #101 (47646163011) registry passed; Windows failed before Rust compile in desktop smoke at line 1242. L7.23 introduced two buttons, stale expected inventory 68 instead of 70. Correct expected count and add actual count diagnostics, uniqueness and mandatory control checks. L7.24 adds one more button; final authored inventory independently counted as 71 distinct names, smoke expects 71. CI execution remains pending.
- [x] Source: native pinned cFSD dungeon definitions, rooms, object geometry, gates, NPC spawn entries, archetypes and agents-in-space. Uses findings/pyd-schemas.tsv pinned 3720952 offsets and known integer dictionary layouts, checked arena/bucket spans/counts, repeated object/entity IDs, presence bits, finite coordinates, explicit guard defaults, bounded output, sorted keys and preserved gate order. Reuses receipt writer, stages separately, integrates into consolidated preview. Synthetic guard and dictionary count/bounds tests; no extracted data in source.
- [x] Source: dedicated desktop/CLI generation and independent legacy parity for seven new tables. Combined with L7.23 resources/room-rocks, nine dungeon runtime output files now have native writers; consolidated writer inventory 47. Real client layout/row parity unverified, unsupported layouts refuse; do not mark dungeon gameplay qualified.
- [ ] Next priority: NPC factions/corporations/derived NPC profiles and station operations/map database/economy prices; finish other registered sections, authored/source provenance, native manifest and transactional publication. Keep active runtime untouched until parity and complete inventory are proved.
- [ ] New full preview CI, actual pinned corpus, portrait routing/retest, Carbon.io cosmetic setting, transaction interruption, private/registry/preferences recovery, clean Windows acceptance and real workload benchmarking remain open.

### L7.25 — NPC corporation/component/spawn and station-operation conversion (2026-12-06)

- [x] Build #111 (47646712866) cancelled during pinned MSVC toolchain installation, not a reported compiler failure. Registry, corrected desktop smoke and ACL passed. No preview ZIP. Cancellation cause not identified; stage changes in one cumulative push to avoid self-superseding intermediate builds.
- [x] Source: native NPC corporations with localized names, faction/station/system relationships, LP tables and tax/security; component inventory using pinned presence flags including high-bit corrections; universal-component guard; reactive spawn base and per-dungeon/faction overrides; station operation services, station type mapping and manufacturing/research factors. Numeric dictionary decoding validates key and bucket layouts, refusing ambiguous maps. Four additional runtime-format files, consolidated inventory 51, separate desktop action and independent legacy parity harness, synthetic component and map/guard fixtures. Authored desktop controls 72 unique names and smoke expects 72.
- [ ] New preview CI compile/test/package and real pinned-client row parity. NPC factions and derived types/bounty, mapObjects.db station projection, price oracle, remaining registered sections, native manifest and publication remain open. Portrait routing, Carbon.io cosmetic setting, interrupted stock patch/restore/registry, clean install and performance qualification remain open. No active bundle replacement.

### L7.26 — stabilization freeze and live Dogma refusal (2026-12-06)

- [x] Build #114 (47647923188) passed CI. Operator reports existing prepared client/settings/bundle PASS but native extraction refuses with Dogma pointer outside bucket arena. Generic message does not establish source row or cause.
- [x] Source correction: validate complete cFSD bucket/record partition before decoding; permit payload-relative cross-bucket sharing only within a verified variable arena. Reject fixed records, header pointers, count overflow and cross-arena spans. Keep zero/empty semantics and existing size/MD5 guards. Resource/row/slot/target diagnostics, no raw strings. Synthetic shared-pointer, invalid-target and empty-end tests. Expand existing independent Dogma parity from three to all eight emitted tables; f32 definitions use widened exact numeric representation.
- [ ] CI and real pinned-client retest required; original refusal may also indicate an incorrect field layout or unsupported pointer layout. Capture new resource/key/slot diagnostics if any refusal remains. Do not weaken validation or claim parity without evidence.
- [ ] FEATURE FREEZE: no new unrelated features, controls or roadmap expansion until existing systems are complete. 51 native runtime writers unchanged; finish missing NPC factions/types/bounty, station DB, price oracle and remaining existing registered sections; fix existing classic/dogma/localization readers against full pinned parity; complete verified manifest and transaction recovery/publication; complete existing backup/restore, preferences/registry, portraits, Carbon.io cosmetic control, Windows installation and populated workload qualification. Keep active content and legacy fallback unchanged until verified. Do not equate CI or existing bundle PASS with fresh preparation or live gameplay.

### L7.27 — live evidence and close NPC bounty / station records (2026-12-06)

- [x] Build #115 passed. Operator L7.26 live log: native Dogma 8 TSV tables staged; corporations 283, components 28839, reactive spawns 1740, station operations 70. Previous pointer refusal resolved for these actions. This is extraction evidence, not independent row parity or fresh bundle acceptance.
- [x] Source: implement the previously outstanding bounty table from category-11 NPCs, multiplier owners, typedogma attribute 481 and existing cFSD numeric dictionary validation; include category-8 types only when an owner multiplier exists, consistent with legacy gather. Existing station writer gains actual mapObjects.db npcStations projection with named schema columns, finite SQLite REAL support, classic region join and services. No SQL execution or client writes. Local DB hash is rechecked during consolidation; no claim of an independent stock hash. Extend independent parity and add synthetic tests. Native runtime writer inventory 53; no new GUI controls (72 unchanged).
- [ ] CI and actual pinned-client extraction/independent parity for the two new files, NPC faction/type profiles, price oracle and remaining registered existing sections, full native manifest and transactional publication. Existing recovery, portrait, installer and performance qualification remain outstanding. Feature freeze continues; active bundle unchanged.

### L7.28 — live evidence and finish existing NPC profile source (2026-12-06)

- [x] Build #116 passed CI. Operator extraction: 1633 groups, 48 categories, 53941 types, 8 Dogma tables, 311678 English messages, 55622 localized taxonomy names (0 missing/empty), classic asteroid belts 40928, solar system content 8490, regions 114, constellations 1184, systems 8490. Extraction evidence only; no new bounty/station output supplied.
- [x] Source: port existing faction profile and combat type writers, including grammar, faction/corp fallback, capability and role order, aliases, prefix tiers, wreck modes, damage, ammo and missile votes, tank, tags, SOF and roaming owners. Existing action now stages eight files, consolidated writer inventory 55; 72 controls unchanged. Extend independent parity and add synthetic rule tests.
- [ ] CI and actual pinned-client exact parity. Remaining NPC regions/trades/loot, pricing, LP and other required existing sections, manifest/publication, fresh Python-free preparation and recovery/portrait/installer/performance qualification. Feature freeze continues; active content unchanged.

### L7.29 — least-complete-first stabilization (2026-12-06)

- [x] Build #117 passed CI. No new live parity evidence since the previous operator log.
- [x] Source: close three missing NPC regional/trade writers using existing R3/C5 rules, kill mission and dungeon faction join, classic station ownership, gate BFS with tied nearest pirates, home-pirate ally fallback, authored region override and byte revalidation, numeric corporation trade dictionaries. Correct bounty attribute selection for all multiplier-bearing types. Add independent parity and synthetic regional-rule tests. 58 runtime writers, 72 GUI controls unchanged.
- [ ] CI and real pinned-client parity of new and previous writers. Priority order (least complete first): missing NPC loot, economy pricing, LP and all remaining manifest-required sections; full native manifest/publication and fresh Python-free preparation; partially implemented recovery, portrait and installation systems; exact parity, clean Windows qualification and performance benchmarking. Do not promote source implementation to complete without applicable tests. No new unrelated features.

### L7.30 + L7.31 cumulative stabilization (2026-12-07)

- [x] Build #118 passed CI. Operator verified prepared files/originals (six), 126919 resources, unchanged preferences, existing legacy CACHEFOLDER, provenance/authored inputs; portrait service displays progressively in Agent Finder. Live catalogue 13 files, dungeon resource 2 files, industry 7 files staged. Classic-more jumps 6991 followed by non-integer footer refusal; dungeon geometry and NPC/stations refused on repeated dungeon ID. Audit confirms 58/90, 32 missing, 0 extra.
- [x] Source: schema-driven string-key classic primary/secondary footers with checked bounds and JSON key type; dungeon outer key parity with reference, retain structural checks and report redundant mismatches, use explicit room reference and enclosing object/entity keys. Add native NPC loot (equipment, tiers, charge groups, clone tags, capital exclusions) and cosmetic licence writers, parity and synthetic fixtures. 60/90 target inventory, 72 controls unchanged.
- [ ] L7.31 still outstanding: price oracle, LP offers, CONCORD/police. Live reader repairs and parity need retest; CI pending. Do not publish active bundle. Combine remaining L7.31 with L7.32 as dependencies allow; L7.33+L7.34 and L7.35+L7.36 may also be grouped subject to gates. Preserve exact audited 90-file target and feature freeze.

### L7.31/L7.32 corrective economy pass (2026-12-07)

- [x] Build #119 failed at E0282 in semantic_dogma.rs all_tags; desktop smoke passed. Explicit BTreeSet<u32> and copied IDs fix the reported compiler error. No validated #119 artifact.
- [x] Source: price oracle (override, recipes/reactions, PI anchors/markup, base/parent, salvage, reprocessing floor, memoization with path/depth cuts and recursive build-min); receipt-checked staged dependencies, five authored hashes rechecked at consolidation. Synthetic oracle tests and independent algorithm parity mode. 61/90 writer target, 72 controls unchanged.
- [ ] CI and live reader/price parity; LP offers, CONCORD/police, remaining resource systems and other audited writers. Keep grouped milestones and feature freeze. Active content publication blocked.

### L7.32 classic reader live refusal follow-up (2026-12-07)

- [x] Build #120 passed CI. Operator verified types 44006, skills 513, seven universe files, belts 249314, PI 470, taxonomy/localization/dogma/classic primary previews. Portrait functional as previously reported.
- [x] Source hardening: classic variable list/object value bounds now follow physical offsets, not logical row/field order; support bounded shared/reordered values as legacy lookup does, retain containment and size limits. Generic string-key primary footers retain unique keys without imposing Rust string collation or unique value offsets. Declared unstored attributes omitted as legacy mapping does. Add context for resource, schema node, field, footer and row ordinal; no client row text in error. Add synthetic reordered/shared offset tests.
- [ ] Real cause of generic classic refusal is not established (operator supplied only generic error). Retest additional classic indexes and send contextual refusal if still failing. CI and live parity pending. 61/90 inventory unchanged; no publication or unrelated features.

### L7.32 targeted dialogs enum repair (2026-12-07)

- [x] Build #121 CI passed. Operator live classic-more: jumps 6991, then dialogs source/schema -> dict -> object -> suppressable -> enum refusal. No live success yet for dialogs. Failure occurs during schema compilation, not record extraction.
- [x] Native enum compiler accepts typed scalar labels (boolean, integer, text, null, finite float), integer/boolean numeric codes, preserves first label for aliases, and follows legacy numeric mode without parsing unused labels. YAML plain booleans accept standard 1.1 spellings; quoted strings stay text. Targeted synthetic boolean-label/alias/raw fixtures and property-specific diagnostics. No change to resource pinning, bounds or runtime writer inventory (61/90).
- [ ] CI and live retest; actual local suppressable schema is not available here, so this is a targeted compatibility repair, not confirmed parity. If refusal remains, obtain the small local schema fragment for that attribute and exact diagnostic. Continue feature freeze.

### L7.33 cumulative LP, salvage and mutator conversion (2026-12-07)

- [x] Build #122 CI passed and operator live-confirmed classic sidecars jumps 6991, dialogs 4233, faction ownership 22. Dungeon geometry 7 files, NPC/stations 12 files incl loot 5420, market/agents/licences 14 files, extensions 7 files, universe/belts/types/skills/PI/industry/resources all staged. Economy 11023 rows; full consolidation 61 verified files; audited 61/90, 29 missing, 0 extra. Prior classic/dungeon reader blockers resolved at extraction level; parity is separate.
- [x] Source: native LP offers from receipt-checked dependencies (table classes, faction parent requirements, charge batching, price rounding, stable IDs, authored overrides, militia condensers, heraldry prices; type names selected from pinned localization), salvage wreck class/race and yield tiers, mutator ranges and deduplicated mappings from pinned dynamicitemattributes. Five additional writers, target 66/90, 24 missing; add parity comparisons and synthetic tests. No new controls, no active publication.
- [ ] CI and live qualification of new writers; CONCORD/police, exploration, geodes, wormholes, Pochven, conquest, FW, proving, store and daily goals remain. Continue combined milestones. Full manifest/publication, fresh Python-free preparation and final qualification remain blocked until required coverage and parity. No unrelated features.

### L7.34 combined wormhole, Pochven, proving and geode writers (2026-12-07)

- [x] Source: seven additional runtime writers (wormhole sites and Sleepers, Pochven Triglavians, proving matches/rewards, geode candidates/picks); existing dependency receipts, pinned layout and name provenance. Wormhole class rules refuse unmatched authored names; geode picks honor optional local file, refuse unknown/conflicting names, intentionally empty selection allowed by legacy design. No invented drops or IDs. 73/90 writer target, 17 outstanding. Add independent comparison and synthetic class fixture. No new controls.
- [ ] Build #123 was in progress when this cumulative build was prepared; CI and local tests of all twelve added writers remain outstanding. Missing: CONCORD/police, exploration, conquest, faction warfare, store, daily goals. Preserve feature freeze and publication gate. Native manifest, full parity, transactional publication and fresh install are not completed by counting writers.

- [x] Build #123 failed cargo check on three Rust 2024 iterator reference patterns in LP filters; add explicit outer reference patterns, retaining the same selection logic. Cumulative successor includes the seven L7.34 writers. CI and live qualification pending.

### L7.35 cumulative police/exploration conversion

- [x] Source: exact faction police prefixes and CONCORD role names, exploration can classification, legacy loot weights and item pools, BPC/rig selection, ancient datacores, site-specific capital components and pirate condensers, AEGIS and Sleeper Cache rules. Receipt-verified dependencies, deterministic outputs, synthetic tests and independent legacy comparisons. 77/90 writer target, 13 remaining (6 conquest, 4 FW, 2 store, 1 daily goals).
- [ ] CI and live verification of 16 additional writers after baseline #122; #123 failed Rust 2024 binding rules, corrected in predecessor. Full native manifest/publication still blocked. No new unrelated features.

### L7.36 static faction warfare, daily goals, NES

- [x] Source: three FW static writers (territory, capture points, scoreboard), native data-only main localization label index, daily goal label and authored-rule validation, NES stable offer IDs, authored selection and SKIN hull/visibility filters, product facts and delivery types. Six additional writers; 83/90 target. Tests/parity comparisons added.
- [ ] Remaining seven: six conquest writers and FW maximum LP from provenance-bound client bytecode. All post-#122 writers require compile and live verification. Publication remains blocked.

### L7.37 conquest native conversion

- [x] Source: six conquest writers, authored season validation, pinned cFSD emitters/traders/recipes, name-based faction/role derivation, exact localization labels and indexed texture pins. Independent legacy comparisons and synthetic fixture. Target 89/90; final remaining writer is bytecode-derived facwar/max_lp.tsv.
- [ ] CI/live extraction and parity for cumulative additions. No active publication; no invented maximum-LP table or empty placeholder. Continue feature freeze.

### L7.38 all 90 native writer implementations (source-level)

- [x] Final missing writer facwar/max_lp.tsv: bounded inert Python 2.7 marshal/bytecode decoder of the two locally unpacked files, exact LOAD_CONST/STORE_NAME group constants and BUILD_MAP/STORE_MAP literal payout table. Existing code.ccp SHA256 provenance and both local pyc MD5 pins verified/rechecked. No Python execution, no guessed values or empty placeholder. Synthetic decoder and opcode tests, independent legacy comparison.
- [x] Native writer inventory target 90/90 (26 stages). All registered output paths implemented in source, no extra files. Operator's last successful baseline 61/90 (#122); #123 Rust binding errors corrected, later cumulative CI runs pending/superseded.
- [ ] CI compilation/test/package, exact pinned client live 90-file consolidation and audit, independent parity of every section; fresh native unpacking of code.ccp (the new bytecode writer requires existing provenance-bound unpacked files), native manifest and transactional publication, recovery/preferences/registry/installer/performance/clean Windows qualification. Publication remains blocked. No claim of fresh Python-free install or live 90/90 until validated.

### L7.39 live mutator extraction correction (2026-12-07)

- [x] #129 Windows CI passed. Operator live stage reproduces all 61 earlier writers, adds LP offers 6324, salvage wrecks 143 and yields 1107. 64/90 staged successfully; consolidated bundle not produced because dynamicitemattributes bucket 115 key 85669 record 30600 refused both numeric dictionary candidates.
- [x] Legacy content_mutators.ranges_rows preserves named min/max endpoints as-is and treats highIsGood u8 as truthy; legacy problems checks finite endpoints, not ascending order. Native decoder now matches that behavior, retains finite checks, pointer/count bounds, duplicate and ambiguous layout refusal. Report descending endpoints/noncanonical flags and per-candidate layout rejection details. Synthetic descending range, optional flag and nonfinite rejection fixture. Correct stale consolidation success wording.
- [ ] Exact cause of this live record remains to be confirmed by retest; CI and pinned-client mutator extraction pending. Remaining live stages: 2 mutator, 2 wormhole, 1 Pochven, 2 proving, 2 geode, 2 police, 2 explore, 3 static FW, 1 daily goals, 2 store, 6 conquest, 1 bytecode FW max LP. Then all-90 consolidation, inventory audit and independent parity. No active publication or new features.
