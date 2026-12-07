# Windows Rust launcher migration

The existing GUI is the compatibility reference. Phase L1 is an incremental native policy core, not a complete GUI replacement. A std-only implementation avoids new external dependencies and unsafe code. The separate branch allows testing without cancelling the current windows11-port preview.

## Parity checklist

| Feature | Current migration state |
|---|---|
| Normal and developer world argument separation | Native L1 with exact legacy comparison |
| Local account signup and first administrator flag | Native L1 with exact legacy comparison |
| Production and developer bot flags | Native L1 with exact legacy comparison |
| Optional diagnostic capture argument | Native L1 with exact legacy comparison |
| Owned listener and greeting checks | Existing Python; L2 |
| Server/bot process ownership and safe stop | Optional native L2; Windows acceptance pending |
| Client process ownership and safe stop | Existing Python; L2 remainder |
| Log view, status and dashboards | Existing Python; L2 |
| Client folder, remembered preferences, credentials | Existing Python; L3/L4 |
| Private ACL directory verification | Existing Python; L3 |
| Client preparation, repair, restore and content checks | Existing Python; L3/L4 |
| NPC/player portrait library and service | Existing Python; L3 |
| Client contract inspection and disabled Carbon.io option | Existing Python; L4; cosmetic switch unverified |
| Full GUI, rollback and native acceptance | L4/L5 |

The native executable plans commands and optionally supervises the real server/bot child. It emits NUL-delimited UTF-8 arguments; the GUI refuses any mismatch and still owns the actual child handles. No shell parsing or credentials pass through the new binary. The planner exits after each plan; an optional L2 supervisor remains active for the child lifetime. Use the existing checkbox to fall back before starting a server. It is enabled by default only when the binary exists. Neither the Python GUI nor Python setup requirement has been removed. This release has no verified speed/RAM improvement; measure the final runtime rather than infer from language choice.

CI includes Rust tests, exact cross-language tests for 16 server configurations (including 4 refusals) and 2 bot configurations, and the same tests from an extracted preview. No actual client is launched by CI. Native end-to-end acceptance is mandatory before switching the default launcher.

## L2: experimental runtime supervision

Enable **Experimental Rust process supervisor (server and bots)** to use the native child handle. Off by default. Existing launch preflight, private ACL checks and exact Rust/Python argument comparison remain mandatory. The supervisor sends the real child PID to the GUI over its stdout pipe, redirects child output to a new per-session log, and observes its exit status. The existing listener ownership and game greeting checks use the actual PID, not the supervisor PID. Stop closes the control pipe; Rust creates the ordinary cooperative stop marker, never force-kills the server or bot. If the GUI disappears, pipe EOF requests the same stop. The GUI continues owning the client and existing stop ordering. The supervisor does not claim to recover from arbitrary supervisor termination or OS crashes; inspect logs and remaining processes after a failed run. Preserve stop markers on nonzero exits. The synthetic self-fixture checks child PID, marker, combined logs, nonzero exit propagation and refusal of already-existing destinations. The native runtime is not yet a complete launcher.

## Branch synchronization

Treat windows11-port as the shared compatibility baseline and windows11-rust-launcher as a feature branch. Before each feature change compare heads, merge accepted shared fixes from the port into Rust, and resolve any conflicts explicitly with both test gates. Do not automatically merge incomplete Rust work back or rewrite published history. Integrate only qualified milestones into the port after review. This is not a background synchronization service.

## L2.1 / L3.1

Supervisor diagnostics now retain a bounded stderr tail, request a normal stop when the PID handshake exceeds 15 seconds, and show the failure instead of waiting indefinitely for readiness. A simultaneous GUI crash may close server and bot pipes concurrently; ordered crash shutdown is not guaranteed. The operator's normal stop ordering is unchanged.

The optional **Experimental Rust portrait index** toggle runs a bounded native scan in the existing background worker. It reads image headers/trailers only, builds an index of paths, and returns validated coverage counts and relative paths to the legacy HTTP reader. It supports both selected-world owned pilot IDs and installed NPC IDs. The existing exclusive Windows socket listener and complete on-request image checks remain in Python; a failed native index explicitly falls back. The build/package smoke compares the native index and coverage with the legacy index and requests fixture images over HTTP. No proprietary images are included. No runtime speed/RAM result is claimed. The native HTTP listener, settings and private directory migration remain open.

## L3.2 shared preference files and Windows control wrapper

Native read/write supports the existing two schema-1 JSON documents, including Unicode and escaping, bounded input and atomic replacement. Only the existing folder paths and portrait opt-in are saved. Identical native saves avoid disk writes. The Python GUI loads native preferences when available and retains the legacy reader fallback. **Experimental Rust settings and Windows verification** opts into native saves and Windows ACL/listener checks. The existing server private ACL module is reused without changing its policy; the exact single-owner loopback check remains a fixed bounded PowerShell OS query. Failure is fail-closed; no bypass. This is not yet a Python-free GUI or an exclusive native HTTP listener. Synthetic settings and actual local socket ownership fixtures are included in packaging tests; Windows CI pending.

## L2.2 / L3.3 native client supervisor

The **Experimental Rust client supervisor** option is off by default. The GUI still verifies the offline copy, pinned manifest, resources and listener ownership before launch. Rust checks the separate tq-offline directory and exact build again and uses the fixed local flags and environment. The credential is sent in a bounded stdin frame, not in the supervisor command line or settings. The actual game client receives its existing /ssoToken argument, as before. No new claim of OS-level credential secrecy. The supervisor reports the true child PID and exit status; listener loss or GUI pipe closure requests termination only of its owned client. The server and bot supervisors still use cooperative markers. Synthetic child tests exercise normal exit and safety stop, and the packaged native log-tail command is bounded. The Python GUI still handles client preparation and the exclusive portrait HTTP listener. No real client acceptance yet.

## L3.4 / L4 foundation

The native portrait HTTP engine now has strict numeric GET/HEAD routes, bounded request and image sizes, matching NPC/player IDs, size fallback and content headers. A transport-free fixture checks responses using synthetic files. It opens no port; the existing exclusive Python listener remains the real service until Windows exclusive socket behavior is qualified. A native shutdown policy specifies the order in which a future integrated controller closes the client, stops/waits for bots, stops/waits for the server and stops portraits. The existing GUI still owns real process orchestration; no ordered crash-recovery claim. All 64 policy input combinations are covered by a Rust unit test. Rust branch CI now allows a running preview to finish rather than continually cancel it during rapid development. Existing port workflow policy is unchanged.

## L4.1 dark launcher interface (transitional)

The existing GUI now uses a dark slate/blue theme, five tabbed sections, a persistent server/client/bot status bar, and a permanent log view. Play & server holds client folder, account, world mode and play/start/stop actions. Client setup has the original repair/plan/verify/restore/content actions; Bots & admin retains worker and private dashboard controls; Portraits retains library selection, coverage and preview; Runtime & diagnostics includes every native toggle and diagnostics action. Carbon.io remains disabled until its cosmetic setting is verified. The actual GUI construction smoke checks 36 page controls and safe initial states without starting a game or touching preferences. The renderer is still Tkinter: the existing no-unsafe/allowlisted-crate policy prevents adding an arbitrary native GUI library without owner approval and audit. No visual validation or gameplay acceptance claimed. A native renderer and integrated runtime remain open.

## L4.2 — ordered End session and clock policy

The Play & server tab now offers End session. Confirm once, close the game normally, and the launcher advances from bot cooperative stop to server save/stop to portrait release. It never forces the client or server closed for this action. Cancel end session halts future steps but cannot undo a stop marker already requested. Native launch core sessions cross-check the Rust shutdown policy against the legacy reference in a worker on state changes; failed or stale decisions are not executed. Existing manual Stop server and Stop bots remain. This is ordered shutdown initiated by the GUI, not guaranteed crash recovery. The clock-policy failure from Build 48 is addressed by replacing raw launcher timing calls with the existing real-wall-clock helpers, without modifying the server test or simulation timing. Windows CI pending.

## L4.3 persistent native portrait processing

The experimental Rust portrait option now enables a persistent Rust HTTP response worker behind the existing exclusive Windows socket adapter. The launcher passes the preflight's validated index once via a bounded private pipe. Each image request reuses that index and native read-only response engine; a failed worker falls back before forwarding a response. The GUI reports startup, active and fallback status. EOF stops the worker; only the read-only helper may be terminated on timeout. The Python socket adapter and GUI remain in place. New real-socket synthetic smoke checks image routes, mutation, worker reuse, exclusivity and shutdown. Windows CI and native gameplay verification pending.

## L4.4 integrated native session controller

The optional Experimental integrated Rust session control consolidates the actual server, bot and client process handles into a single controller. Existing preflight and exact launch-plan checks still run; the GUI uses bounded private command frames and PID/exit events. Normal server stop is refused while client/bots are active. Loss of the GUI command pipe drains the owned client first, then cooperative bots, then the server. The controller never forcibly terminates a server or bot. A controller/OS crash can still leave exit status unconfirmed; inspect processes and logs before restarting. Portrait service remains separately owned by the existing GUI. The fixture uses only synthetic children, not the game. Windows CI and live acceptance pending. The old independent supervisors and legacy launch options remain.

## L4.5 readiness and recovery

The native verification option uses one Rust readiness command for local listener ownership, optional dashboard ownership, bounded existing native protocol greeting and a second ownership check. Integrated client and bot starts recheck ownership. The controller observes pipe loss before executing queued starts, bounds stop retries, and rejected stop acknowledgements restore manual controls. Unconfirmed exits lock new sessions and maintenance in that GUI instance; check Task Manager and logs before reopening. No server/bot force termination. Native GUI and exclusive socket still require an approved audited dependency or qualified OS adapter. Windows CI and live acceptance pending.

## L5.1 native content bundle integrity

The optional native settings/verification path now validates the locally extracted pinned content bundle with a streaming Rust SHA-256 implementation, exact file row counts, core sections, data hash, extractor fingerprint and authored input hashes. It refuses interrupted preparation, malformed or duplicate records and redirected paths. The selected-client source/cache provenance and canonical archive/patch verification remain separate mandatory legacy checks; this is not native extraction or client patching. Synthetic fixture compares independent hashlib values and corruptions; Windows CI pending. Native verification failure refuses startup, not a weaker fallback.

## L5.2 native selected-client provenance

Native verification now combines bundle integrity with selected-client provenance at startup and checks source provenance again before play. Rust checks the pinned separate client directory, the extracted archive fingerprint, legacy MD5 records for local unpacked bytecode, recorded resource index MD5s and cache path existence. The resource index check deliberately matches the previous provenance check; it is not a full resource-cache hash scan. Exact canonical patch and preference verification still run using the established patcher. Native source failures refuse launch. The package fixture uses invented files and independent hashlib digests. At the owner's request CI again cancels older runs on a new commit within the same branch. Completed artifacts are unaffected. Full native GUI, exclusive listener and client setup remain open.

## L5.3 prepared-client verification

Native verification uses the compiled 3720952 manifest, exact whole-file SHA-256 for ordinary patched files and backups, and the existing canonical archive hash algorithm for code.ccp with bounded Rust zlib decoding. It validates local and central ZIP headers, CRC, member sizes and padding, inflated hashes, and the canonical full archive digest. It also verifies local resource file sizes and paths. The existing Python prefs and CACHEFOLDER checks remain mandatory via a settings-only command; that command is not a standalone client verification. Applying, repairing, reverting and content extraction still use existing tools. Synthetic tests compare independent Python zlib/hashlib calculations at different compression levels. Native trust failure refuses play, not a weaker fallback. No new dependencies; live acceptance and Windows CI pending.

## L5.4 native launch settings verification

Native play now verifies the separate pinned prepared client, stock backups, archive, cache file sizes, required/forbidden local client preferences and the current-user CACHEFOLDER value, returning the compiled launch contract only on success. Preferences use the established Windows drive-letter profile convention and every matching settings directory. Duplicate required keys are refused rather than guessed. The registry query is a fixed read-only PowerShell OS adapter, with bounded output and timeout; it never changes registry state. The native path no longer calls the Python patcher for play verification or launch-env. The Python GUI and explicit preparation/repair/restore/content tools remain available. Synthetic fixtures do not edit the real registry or start the game. Windows CI pending; no native gameplay acceptance claim.

## L5.5 native maintenance

With the experimental native verification option, Plan first classifies all pinned files and originals in Rust. Verify uses the native launch and bundle gates. Restore retains the existing closed-process, separate-copy and cache consent workflow, stages every verified original in a fresh same-directory temporary file, rechecks the client and local ports, then restores only prepared targets. Stock files and original backups are not rewritten. Existing receipt-aware preference and shared registry restoration run afterward. If any state is unknown, backup damaged, or staging path occupied, the native step refuses; no automatic guessing or removal of pre-existing temporary files. A multi-file restore may still be partially committed on an OS failure; retain backups and rerun Plan. Prepare/repair still uses the existing patcher and content tools after the native plan. Windows CI and real-client verification remain pending.

## L5.6 native bytecode extraction

When native verification is enabled, Prepare/repair and Rebuild content use a Rust stored-ZIP/zlib extractor for inert local bytecode. It refuses unsupported archive forms and non-ASCII filenames rather than guessing Windows aliases; the legacy extractor remains available when the option is disabled. The existing preparation lock, fresh disposable stage, before/after archive fingerprint, pending marker and publication remain in place. The domain content section extractor remains Python. Native Verify now retains domain-specific content checks after native hashes; hashes alone are not a replacement for those checks. Synthetic archives exercise duplicate resolution and malformed inputs. CI and real-client acceptance remain pending.

## L5.7 qualification repair

Build 60 failed the clock policy lint on the native restore port check. The maintenance socket connect now uses the sanctioned real-time clock boundary; game simulation timing and existing clock test stay unchanged. CI runs the clock test and native launcher units before the longer targeted suite, records separate native unit and executable smoke results, and requires both receipts for preview/full packaging. The integrated command reader no longer blocks on a full queue: a protocol fault triggers orderly drain. In-flight readiness/play callbacks respect recovery and shutdown state; content maintenance is blocked while portraits remain active. Full Verify runs its existing pending-marker recovery before the native integrity check. CI is still required before a cumulative test release.

## L5.8 readiness and cancellation efficiency

Native preview Build 61 (47509146819) succeeded. The next source revision batches the required game and optional dashboard listener ownership checks, including after the greeting. Both required ports must have exactly one IPv4 loopback listener owned by the expected PID. A disconnected integrated session cancels only its read-only OS query, not a server or bot. This retains the existing PowerShell OS adapter and adds no crates. Synthetic unit and executable smoke checks are included; qualification of this new revision remains pending.

## L5.9 preparation qualification

Experimental native Plan/Prepare now checks the selected offline profile before the legacy writer or cache registry changes. Missing or incorrect required values are repairable, while duplicate required or forbidden keys refuse. After apply, native settings and cache checks run before extraction; native bundle and source verification must pass after publication before success is reported. The receipt-aware patch writer, cache mutation and domain extraction remain Python. No proprietary client has been used in these synthetic tests; cumulative CI and operator acceptance remain necessary.

## L6.1 native preference transformation

The optional native Prepare path now invokes a bounded Rust preference byte transform before the legacy patcher's write loop. Its exact output must agree with the existing Python policy; disagreement is a refusal, not a fallback. The writer keeps existing prior receipts and restoration behavior. This migrates the transformation, not the complete write transaction or registry mutation. Synthetic parity and idempotence fixtures are included; Windows CI and operator testing remain pending.

## L7.1 desktop renderer preview

Build 64 succeeded. Launch-Native.cmd opens a separate dark Windows desktop window via Rust and a fixed WinForms OS adapter. Its available preference, read-only verification and log operations do not require Python. The five pages state unavailable live features. Use Launch.cmd for gameplay and Prepare-Client.cmd for preparation/restore. The adapter honors local PowerShell execution policy; do not weaken system policy. This is not the final native GUI or Python-free distribution. A real control-construction smoke is included.

## L7.2 desktop server preview

The new desktop window can request a solo production server session after native pinned content/source and local port preflight. Rust owns the process and cooperative shutdown; the GUI never force-kills the server. Readiness is a separate owned-listener/greeting check. The UI loads remembered folders on first show, stops its timer when idle, and reads only a bounded tail when the server log metadata changes. A failed/unconfirmed exit blocks desktop restart. Full live testing is still required. Use the legacy launcher for client login, admin/dev, bots and portraits.

## L7.3 desktop repair and client login

Build 66 failed at desktop parsing, after Rust and earlier native fixtures passed. The duplicate event fragments are removed; CI now parses and constructs the controls before compilation. The desktop adds masked local login and owned-client close via the existing private Rust session pipe. The Rust desktop owner rechecks the pinned selected client, resources, settings and local listener before spawning. The complete legacy launcher remains available; live acceptance and new CI are pending.

## L7.4 desktop modes, bots and source builds

Use Launch-Native.cmd after preparing the client and content. Select Solo production, Production administration or Developer world before Start. Admin/dev use private ACL-checked control folders; dev has separate saves. Bots & admin exposes owned worker start/stop and a freshly verified loopback dashboard. The session label shows elapsed time and server working-set MiB sampled every five seconds; this is not a benchmark. The desktop requires no Python for these actions. Portrait runtime and preparation still use existing tools.

Build from a clean matching Git checkout on Windows 11 with Visual Studio C++ build tools, Rust 1.93.0 MSVC and 64-bit Python 3.11+ (build only). Extract the `audited-windows-registry` Actions artifact, then run `Build-From-Source.cmd -RegistrySource C:\path\to\windows-registry -Mode Preview -Jobs 2`. On later builds omit RegistrySource to reuse the verified registry. `-CheckOnly` checks prerequisites without compilation; `-Mode Targeted` runs shorter checks; `-Mode Qualification` runs full qualification. Add `-Package` for a receipt-gated ZIP (clean Git checkout required). No automatic toolchain installation, Docker or unaudited crate download. The source archive included with the preview is useful for reading, but official package generation requires matching Git history. CI and live acceptance of L7.4 are pending.

## L7.5 guided Windows source build setup

Run `Setup-Build.cmd -CheckOnly` for prerequisite probes. Run `Setup-Build.cmd -Install` for individually confirmed vendor installations, then rerun after any required reboot or terminal refresh. Existing Visual Studio installations may need the Desktop development with C++ workload and SDK selected in Visual Studio Installer. For the audited registry, either pass `-RegistrySource` pointing to the extracted windows-registry directory, or `-RegistryRun <successful-run-id> -Install` to download the named artifact using authenticated GitHub CLI. The crate digests are still verified against the checkout. Use `-DownloadContentDependencies` to fetch pinned wheels and `-Build -Mode Preview -Jobs 2 -Package` to build and package after checks. `Build-From-Source.cmd -Setup` also runs the guided prerequisites. No automatic system changes without the install option and confirmation; no Docker. Runtime Python-free desktop does not yet cover all preparation. A new native restore-originals button only restores pinned client files, not preferences/cache; close all clients and servers before confirming. Keep backups.

## L7.6 monitoring and native patch dry run

Desktop session monitoring samples server/bot/client working set and CPU every five seconds while active, verifies listener ownership periodically, and supports current/last session server and bot log tails. The portrait page can scan coverage of the selected stopped world using Rust without launching HTTP. Client setup's native binary dry run generates and checks four pinned binary results in memory without writing to the client. Full preparation still uses the existing tools. These are source changes pending CI/live testing.

## L7.7 optional portrait listener and file generation

The desktop can opt into a session-owned exclusive loopback portrait listener on port 8091. The fixed Windows adapter forwards bounded requests to the Rust roster worker; coverage is indexed before server startup. Failure leaves normal startup available, and closing the session requests adapter shutdown. Live client image binding still requires acceptance. Native patch dry run now includes start.ini and code.ccp in addition to pinned binaries. The existing Rust compressor must fit each archive slot, otherwise generation refuses; no client writes occur. Embedded bot configuration, transaction publication and full settings recovery remain pending.

## L7.8 embedded bot and administration controls

Build 71 failed because the native patch refusal test tried to borrow a byte-string reference as mutable; the owned-array fixture now tests the same refusal and unchanged bytes. The Bots & admin tab includes server status/save, group list, spawn, restart (production), pause/resume and despawn with developer-only loadout fields. The Rust helper verifies local listener ownership and the private ACL-checked token; server action policy remains authoritative. Mutating actions report acceptance, not assumed bot counts. Use the existing dashboard for richer inspection. New controls remain preview until CI and live tests pass.

## L7.9 native preparation preview

The desktop Prepare / resume pinned files action requires explicit closed-process/offline-copy confirmation and uses a resumable native transaction. The operator must keep all original backups. Complete staged files are hash-verified and reused; unknown or partial stage bytes refuse and require inspection. Settings/registry and content are verified afterward, not generated. Do not run legacy preparation or restore concurrently. Real client compressor slot fit and Windows publication remain to be qualified.

The Backups & storage tab supports stopped-world world.dat snapshots, verified restore with a pre-restore snapshot, managed session log inventory, explicit archive and free space check. It does not back up private controls or resources and is not a full server disaster-recovery image. Bot presets store only non-secret group/loadout values. Portrait preview opens a numeric local route after PID ownership verification. Use the separate established tools for settings/cache and content preparation until those paths are migrated.

## L7.10 preference transaction and build 73 repair

The native Prepare / resume action now prepares the selected offline preference profile after file verification. Native receipts retain the exact original file bytes and expected prepared hash. Restore native preference receipts only changes files still matching the recorded original or prepared state; external changes and existing legacy receipts refuse. Complete staging may be resumed; preserve partial or unknown files for inspection. Current-user registry and semantic content extraction are not migrated yet. Build 73's clock helpers were accidentally associated functions inside Slot; they now reside at module scope. All existing qualification gates remain enabled.

## L7.11 native cache and portrait transport

The desktop preparation chain includes current-user CACHEFOLDER configuration after a separate consent prompt. Native cache receipt and lock are stored in the selected offline copy. Only the exact owned value is restored; external edits or legacy receipts refuse. The fixed Windows adapter uses .NET registry APIs, not Python, and a receipt-only smoke fixture leaves the registry untouched. Portrait HTTP transport now uses typed binary .NET I/O and the same Rust worker, with bounded header/frame exchange and failure diagnostics. The actual Windows smoke and real client acceptance remain pending. Semantic content still needs the established extraction tools.

## L7.12 transport and legacy reuse

The desktop portrait transport negotiates a binary v2 roster handshake before exposing its exclusive port. A single initial UTF-8 preamble is accepted only at that boundary (and the first private desktop session command); subsequent frames remain strictly bounded. This addresses the suspected .NET writer preamble behind Build 75's invalid frame length. Prepared legacy preferences and CACHEFOLDER can be reused without changing their receipts; use established tools for legacy restoration. Native preferences use a single operation lock and a 64 MiB plan memory cap. New native control directories reuse the legacy identity on ASCII local installation paths; existing desktop control state is preserved and dual directories refuse. The running desktop checks portrait ownership periodically. Semantic extraction and Windows live acceptance remain separate.

## L7.13 legacy restoration and retention

Build 76 passed development preview qualification. Native preference restoration supports the exact legacy schema and changes only recorded manifest keys that still match the prepared or original value; unrelated lines are preserved. Legacy CACHEFOLDER restoration validates the Python-emitted receipt schema and target, then restores only the owned registry value. Keep receipts on conflict. The Backups & storage tab previews and applies a stopped-server archive policy using age in days and a minimum newest-log count per role. No automatic deletion or background schedule; archives occupy space until moved. Live registry and actual client acceptance remain separate.

Paired backups create a world snapshot and separately capture persistent private control files (accounts.tsv, bots.tsv and admin.token, including absence) inside a dedicated ACL-protected profile directory. A private restore requires the already restored matching world hash, same control identity and mode; it creates a protected safety snapshot first. Keep its displayed ID to retry interrupted publication. Transient link credentials are not backed up. These are two stopped operations, not an atomic cross-directory transaction; use the same Windows profile and installation. Do not copy private snapshots to a repository or shared location.

### Native semantic reader preview

The Client setup tab can stage group/category IDs and localization message IDs from pinned local cFSD resources. This is the first semantic reader, not a full content extraction replacement. Outputs are kept in a fresh ignored `out/semantic-taxonomy-<id>` directory; no raw data enters stdout or Git. The existing full extractor remains mandatory until all readers and parity checks are migrated.

### Operator acceptance and benchmarking

On a clean x64 Windows 11 VM or spare machine, run `Setup-Build.cmd -CheckOnly`, then the documented opt-in `Setup-Build.cmd -Install` workflow with the audited registry source/run, and `Build-From-Source.cmd -Mode Preview -Jobs 2 -Package`. Extract the qualified package to a separate path. Use a locally owned separate pinned build 3720952 offline copy and the native dry-run first; verify original backups and preparation, preferences/cache restore, actual gameplay and portrait routes. Use a disposable developer world for admin spawn/pause/resume/despawn tests. Test paired backup/restore on a disposable saved world before using production. Never send client files, credentials or private snapshots to GitHub.

For repeatable CPU/RAM and process I/O sampling, use `powershell -NoProfile -File tools/windows/Measure-Runtime.ps1 -ProcessId 1234,5678 -Seconds 60 -Interval 5 -Drive C:` with the actual owned server/bot PIDs. Compare identical workloads after a warmup: idle, login, mining/combat, bot load and save/stop. The tool reports normalized host CPU, sampled peak working set, process read/write transfer counters and optional logical-drive throughput. It does not measure physical SSD NAND writes, and does not write report files. Hosted Windows CI is synthetic, not a clean consumer Windows 11 installation or a live game benchmark.

## L7.14 maintenance safety

During prepare or restore the local game ports must have no active listeners. The Windows maintenance gate now queries the OS listener table, not a short TCP connection timeout. If an active listener exists, save and stop the owning server normally. If the query cannot be confirmed, inspect Get-NetTCPConnection -State Listen and retry; never start the server or change firewall settings to satisfy a maintenance check. The change still requires Windows CI qualification.

The L7.14 six-tab desktop uses a dark industrial palette, cyan primary actions, amber maintenance warnings, a compact original orbital icon and **IN RUST WE TRUST** branding. The right panel reports actual operation failures, not fabricated issue counts. The log wraps and normalizes Rust LF output to Windows CRLF. The icon asset is required in the package. Full semantic extraction and live acceptance remain separate.

The native taxonomy preview now also extracts basic type rows (IDs, group/name message IDs and selected optional physical fields). Its version-2 receipt records each output digest and source MD5; it processes one raw resource at a time. This remains local preview staging, not a complete content bundle or proof of client parity.

### L7.15 native dogma / skills preview

Client setup includes **Extract native dogma / skills preview**. It uses the pinned layouts in tools/dogma.py for attribute categories, units, attribute definitions, effect definitions and modifiers, per-type attributes/effects, and required skills. It checks bounded bucket-local pointers, referenced type/group/attribute/effect IDs, and required skills against the typedogma skill pairs. The resulting preview TSVs use escaped text and are **not** runtime bundle files. A fresh out/semantic-dogma-<id>.pending directory is renamed only after all tables and a digest/source-pin receipt are written. Failed stages are preserved; rerun with a fresh ID. No proprietary resource rows enter Git. Actual pinned-client parity, localization and the remaining readers are still required.

The **Extract native English localization** action decodes the documented en-us protocol-0 data format without running Python or client code. It produces a separate `out/semantic-localization-<id>/messages.tsv` with escaped raw text and a source-pin/output-digest receipt. The decoder rejects executable opcodes and caps source size, graph nodes, edges, decoded strings and output. It does not evaluate substitution tokens, extract label paths, or generate the runtime bundle. Actual corpus parity and joining names into types remain next gates.

## L7.16 conversion status and dark workspace

The six sections now use a custom dark panel deck, with themed nested inputs and drop-down items. Windows-controlled chrome and OS dialogs may still follow the OS theme. No custom native window hooks or additional runtime dependencies. Operator logs confirm reuse of a previously prepared pinned client and taxonomy extraction, not stock patch generation. Continue using the same installation root, client folder and world mode. The legacy `Launch.cmd` and `Launch-Native.cmd` share the existing preference files; switch by starting `Launch-Native.cmd` after gracefully stopping all old launcher processes. Keep `Launch.cmd` and the legacy setup tools as fallbacks until full semantic generation and live acceptance pass. Do not copy or delete saves, registry receipts or private control directories to switch launchers.

**Extract localized ship & item names** joins the pinned category/group/type records with the native English localization reader and produces `names.tsv` alongside the taxonomy TSVs. Unresolved/empty names remain explicitly missing, not invented. The receipt records the input localization pin and output hashes. Taxonomy previews now use a `.pending` staging directory before publication. This is a semantic milestone, not the server-ready bundle; classic FSD and other sections remain outstanding.

## L7.17 classic FSD preview

The Client setup action **Extract classic FSD preview** reads embedded optimized protocol-0 schemas and primary integer-key rows of the two pinned classic resources used by the universe/belt pipeline. The symbolic OrderedDict case never resolves or executes a Python callable. Unsupported schemas, secondary indexes and corrupt bounds refuse. Each JSONL row is a key/value pair; output remains in local `out/semantic-classic-<id>` with digest receipt; failures preserve `.pending`. External YAML, SQLite static tables, secondary indexes and full runtime transformations are not yet supported. Live parity required.

### Native qualification and conversion

Use **Qualify patch generation from original backups** to exercise the native transforms on stock bytes without changing any file. **Check native launcher migration readiness** verifies the prepared client, settings and existing runtime bundle (including its listed files' actual bytes). This is a reuse gate, not fresh native content assembly. The combined preview action runs localized taxonomy, dogma and classic readers sequentially, stopping on failure; completed previews are separate from out/content.

For actual pinned-client reader parity on the owner's stopped Windows installation, run `py -3 -I tools/windows/qualify_native.py --client "D:\EVE\tq-offline" --section all` (substitute the actual local path). The established Python readers are used only as independent qualification references. The tool does not alter the client or out/content, but native readers create local preview outputs under out/. It prints only pass/fail counts, not proprietary rows. It covers raw English text, type attributes/effects/skills and two classic primary tables, not all content sections. Stock regeneration, publication/interrupt recovery, live private restore, registry restore, gameplay and clean Windows acceptance must be independently verified before making Launch.cmd native by default.

**Generate runtime-format skills preview** assembles the first actual server file format, `types/skills.tsv`, from native taxonomy, localization and dogma readers. The local preview receipt records exact input MD5s and output SHA-256. `qualify_native.py --section skills` compares semantic rows against the existing independent Python tool. It does not require byte-identical comment/float formatting, and does not change the active bundle. Other sections, manifest producer and safe full bundle publication remain open.

### L7.18 sidecar schemas

Classic FSD preview also reads the optimized YAML sidecars of regions, constellations and systems. Only the documented restricted grammar is accepted; aliases are inert references, not external includes. Both schema and data pins are recorded. The independent classic parity check covers the added tables. Unsupported schemas refuse without replacing runtime content.

**Generate runtime-format ship & item data** produces local `types/typedata.tsv` preview with type, attribute, attrmeta, effect and modifier records. It uses the existing category/group selection rules, preserves effect order, and refuses missing definitions. Compare against the independent legacy reader using `qualify_native.py --section types`. It remains separate from the active bundle until qualification.

### L7.19 universe runtime preview

**Generate runtime-format universe data** projects six runtime files from pinned classic resources, English names and type radii. It writes to `out/semantic-universe-<id>` only, including structured celestial system comments and resolved gate destinations, and records source/schema pins and output hashes. Independent parity: `qualify_native.py --section universe`. The dock-locators file still requires its separate cFSD graphic reader. No active content is replaced; parity on the real pinned installation remains mandatory.

**Generate runtime-format asteroid belts** and **Generate runtime-format planetary industry** generate `belts/rocks.tsv` and `planets/pi-statics.tsv` in separate stages with source pins and output hashes. The PI reader decodes the nested cFSD dictionaries rather than guessing recipes. Compare on your stopped pinned client with `qualify_native.py --section belts` and `--section planets`. No existing runtime bundle is changed.

The universe preview additionally emits `universe/dock-locators.tsv`, using the pinned graphic IDs and directional locator records; seven universe files now participate in the independent parity check. All four built-in section writers are present in source, but the additional registered sections and bundle manifest/publication still require native migration. Do not replace runtime content with these stages.

**Build and verify native core content stage** generates all four built-in sections, verifies all eleven file receipts, rehashes the pinned source resources, and assembles a separate `out/native-builtins-<id>` tree with `NATIVE-BUILTINS.tsv`. This is deliberately not `out/content` or a complete runtime manifest; registered extensions are missing, and publication is blocked. Run on a stopped installation. The legacy full preparation path remains necessary.

**Generate wallet, deployables & moon mining** produces five registered-section files in `out/semantic-extensions-<id>`: wallet entry names, deployable units, skill injectors, moon beacons and Metenox. Use `qualify_native.py --section extensions` for independent local comparison. Active content remains untouched.

L7.20 adds a bounded native reader for standalone UTF-8 SQLite fsdlite cache tables and a strict data-only JSON decoder. SKIN licence and hull mappings join the registered-section stage, including type category and references. Other cache formats (e.g. blueprints, fighter abilities) require further projections. No SQLite files are modified and WAL replay is not supported; actual corpus parity remains required.

**Extract additional classic sidecars & indexes** attempts the jumps, dialogs and faction ownership sidecars, including named integer secondary indexes. Unsupported non-integer layouts refuse. `qualify_native.py --section classic-more` independently compares primary and secondary rows. The consolidated native stage now includes eighteen files across built-in and selected registered sections, with the same hash and source verification. It remains an incomplete inventory, not MANIFEST.tsv.

**Generate fighters, warfare buffs & blueprints** builds seven additional runtime-format files from the pinned SQLite caches, including localized names and the existing fighter-to-dogma effect mapping. `qualify_native.py --section industry` compares with the legacy projections. The consolidated stage now has 25 files. Industry prices and stations remain separate; this does not complete the economy section or permit runtime publication.

**Generate market catalogue & agent tables** produces six types2 files and five foundational agent files, using the existing pinned type counts, native source hashes and station-to-system mapping. `qualify_native.py --section catalogue` checks each file against the original pure projections. The consolidated stage contains 36 file writers; missions/messages, full NPC/dungeons and economy pricing/stations remain open.

The catalogue action also emits `agents/missions.tsv` and `agents/mission-messages.tsv`, including the legacy mission-family, level, chain, rewards and localized title derivations. The standing dictionary decoder refuses ambiguous layouts. The current registered agents section's seven files now have native writers, and the consolidated stage contains 38 files. Actual client parity is required; full dungeon/NPC and economy sections are not migrated yet.

**Generate dungeon resources & room rocks** stages `dungeons/resources.tsv` and `dungeons/room-rocks.tsv` from the pinned classic resource tables. The ore-band projection uses the existing security boundary (0.45) and strict greater-than-one-percent belt-share rule. Gas and ice retain their type lists without an ore band. Use `qualify_native.py --section dungeon-resources` on the stopped pinned client to compare every row independently. The consolidated stage now has 40 runtime-format file writers; geometry, NPC spawning and other registered sections remain separate.

**Audit missing native content writers** compares the native writer inventory against the verified existing full pinned runtime manifest, lists missing and extra relative filenames, and leaves all files unchanged. It requires an existing verified bundle and a stopped server. This reports writer coverage only, not parity, fresh-install readiness or permission to publish. `native-content-coverage <root> <client>` is the equivalent CLI action.

**Generate dungeon geometry & NPC spawns** stages seven runtime-format tables: definitions, rooms, objects, gates, spawns, archetypes and agents in space, using the pinned cFSD schema and bounded nested integer dictionaries. Combined with the two dungeon resource tables, all nine legacy dungeon-section outputs have native writers. Run `qualify_native.py --section dungeon-geometry` to compare against the original Python reference on the stopped pinned client. The consolidated native writer inventory is 47 files. These stages are not active runtime publication; live parity and remaining NPC/economy sections are mandatory.

**Generate NPC corporations, components & station operations** adds four staged runtime-format files: corporations (localized names and relationships), all pinned component presence flags including the three high-bit fixes, reactive spawn base and per-dungeon/faction overrides, and station operations with service and race-to-station-type maps. `qualify_native.py --section npc-stations` independently compares them against the legacy reader. The consolidated writer inventory is 51. NPC faction profiles, NPC types, bounty derivation, station database records, economy prices and publication are still outstanding; the stage does not change active content.

### Existing-feature stabilization (L7.26)
The native cFSD reader now prevalidates every fixed record partition and follows payload-relative pointers across verified variable arenas. Shared pointers are allowed; header, fixed-record, count overflow and truncated targets are rejected. Errors identify the resource, bucket, record key, slot and target (numeric metadata only). The operator's original generic pointer error is not enough to determine the exact row or prove the fix on the real client. Re-run the existing Dogma preview and the existing native core content stage with the stopped pinned client. The optional independent `qualify_native.py --section dogma` check now covers all eight emitted tables, including effect modifiers. Active content is unchanged.

### L7.27 existing NPC and station completion
The existing NPC/stations action now also stages `npc/bounty.tsv` (Dogma attribute 481 and owner multipliers) and `stations/stations.tsv` (read-only client mapObjects.db, classic system regions and station-operation services). The station source uses a bounded rowid SQLite reader, named column validation and local database MD5 receipt revalidation; it is not an independently known stock hash. Sidecars and unsupported layouts refuse. No Python is needed for those writers. The independent parity section checks all six files, including numeric bounty maps. The consolidated inventory is now 53 runtime writers. Real client verification for these two new outputs is pending.

### L7.28 existing NPC profile writers
The existing NPC/station action stages all six legacy NPC files plus both station files. Native rules port group grammar, faction fallback, capabilities, roles, aliases, prefix tiers, wrecks, damage, ammunition votes, tank, tags, SOF and owner mapping. Independent parity covers all eight. Consolidated inventory is 55 files; no active publication or new controls. Real client qualification remains required.

### L7.29 regional NPC and trade completion
The existing NPC/station stage now adds regional pirate assignments, home-pirate selection and corporate trades. It derives pirate membership from corporation security and kill missions, uses multi-source gate BFS and classic station ownership, preserves R3 priority/secondary/override rules, and rechecks authored override bytes during consolidation. No new controls or active content writes. Eleven staged NPC/station files; 58 consolidated runtime writers. Loot remains outstanding. Independent parity includes the three new projections; real client qualification still required.

### L7.30/L7.31 cumulative repair and content pass
Classic preview accepts schema-described string-key footers including secondary indices; integer runtime projections remain restricted. Dungeon dictionary keys now follow the established generator rather than requiring redundant row IDs to match; mismatches are counted, container and room references remain checked. NPC loot pools and ship cosmetic licence rows are native, with independent legacy comparison. 60/90 audited writers; no active publication. Price oracle, LP offers, CONCORD/police and other required writers are still open. Live extraction/CI pending.

### L7.31/L7.32 corrective economy pass
Build #119 failed at Rust E0282: ambiguous NPC loot tag set. Use explicit u32 and copied IDs. The existing core stage now derives reference prices and build-min values with the legacy recipe/reaction/PI/base/parent/salvage rules, floor and cycle/depth semantics, receipt-checked dependencies and five authored input hashes. 61/90 writers, controls unchanged. The parity harness compares the independent legacy price algorithm over the staged dependencies; separate source parity remains required. LP, CONCORD/police and other missing files remain open. No active publication.

### Classic reader follow-up after #120
Variable list and object spans are bounded by the next physical offset even when schema order differs from byte order or values share offsets. Generic string-key primary footers preserve declared order and enforce unique keys. Diagnostics identify source/schema, primary/secondary index, row ordinal and schema field without dumping client row data. This is a candidate repair for the generic live refusal, not confirmed root cause. Retest against pinned client; no active content changed.

### Dialogs enum compatibility
Build #121's live diagnostic isolates the refusal to the suppressable enum schema. Native enum decoding now preserves scalar key types and the first matching label, and numeric-mode enums skip unused name tables as the reference does. Add synthetic boolean-labelled and aliased enums; retain all source and data bounds. Exact client schema and row parity are still to be qualified.

### L7.33 cumulative writer pass
Operator confirmed #122 consolidated all 61 native files, including 11,023 reference prices. Native core stage adds LP offers, salvage wreck/yield tables and mutator ranges/mappings (66 writers target). Uses existing receipt-checked dependencies and hashes of LP authored inputs; compares legacy derivations in the operator economy qualification mode. No active content writes. CI and pinned-client parity remain pending.

### L7.34 combined registered sections
Native core stage adds wormhole sites/Sleepers, Pochven Triglavians, proving matches/rewards and geode picks/candidates. Authored wormhole names must resolve; local geode picks are optional but their presence and checksum are bound to consolidation. No geodes are selected when picks are empty (legacy behavior). 73/90 source target. Live verification and parity remain outstanding; publication blocked.

### L7.35 police and exploration conversion
Native core stage adds police forces, CONCORD roles, exploration general pools and site-specific loot following authored legacy selection and weighting. 77/90 source writer target. Full source parity and Windows live acceptance pending. No active publication.

### L7.36 static FW, daily goals and store
Adds faction-war territories, capture points and scoreboards, main localization labels, authored daily goals, NES offers and delivery types. 83/90 source target; maximum LP is still a separate bytecode task. Live qualification required.

### L7.37 conquest sections
Six conquest tables join the native core stage: emitters, traders, recipes, texts, textures and NPC roles. Source pins, season validation and parity harness retained. 89/90 writer source target; faction-war maximum LP remains bytecode-derived. No active publication.

### L7.38 full native writer inventory
The final faction-war max LP writer reads only the literal map in the locally unpacked Python 2.7 code objects using bounded Rust data-only parsing. It requires the existing code.ccp provenance stamp and both local pyc files; no Python is executed. This does not implement fresh native code.ccp unpacking. The cumulative inventory contains 90 writer paths, with CI/live extraction and exact parity still required. Active publication stays blocked.

### L7.39 mutator live refusal
#129 passed CI and the operator staged 64 files, including LP and salvage. The mutator reader now preserves descending named endpoints and optional truthy u8 flags as the reference does. Finite and structural validation remain intact; individual candidate rejection reasons are included if another layout refuses. Retest full core staging; do not publish until parity and manifest/transaction qualification pass.
