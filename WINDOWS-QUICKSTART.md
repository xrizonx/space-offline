# Space Offline – Windows 11 local-only development preview

Modified by xrizonx, 2026-12-04. Not affiliated with CCP. This is a development
preview, not a fully qualified release or a verified client gameplay build.

## 1. Extract and check
Extract the inner ZIP into a fresh, short path (for example F:\SpaceOffline).
Install Python 3.11 or later with Tkinter and the Python launcher if needed.
Run Setup.cmd. It verifies the included executables and required setup files.
No Rust, Docker or C++ compiler is required for the precompiled preview.

## 2. Prepare your own client
Use a lawfully obtained complete build 3720952 (V24.02) and its resource cache.
Make an ordinary separate copy outside this project:

    F:\EVE-offline\tq-offline\start.ini
    F:\EVE-offline\tq-offline\code.ccp
    F:\EVE-offline\tq-offline\resfileindex.txt
    F:\EVE-offline\tq-offline\bin64\exefile.exe
    F:\EVE-offline\ResFiles\

Never use the live tq folder, a junction, or a hard-linked writable copy.
Do not change the build number to make an unsupported client pass. The official
launcher may not provide this older build. The preview contains no client.

Close all clients, helpers and servers. Preparation does not require any network
adapter, Internet connection or loopback inventory. LAN/WAN connections may remain
active. The project is local-only, not a Windows network jail; connected-host play
does not guarantee that proprietary client helpers cannot contact external services.

Run Prepare-Client.cmd. Select Plan first, then Prepare and verify with explicit
permission to modify only your separate copy. Keep the original backups. The
tools unpack local bytecode (never execute it), extract content, create the
manifest and verify the full bundle. Use Verify to check an existing preparation.
Restore uses the existing backup-aware restore procedure. No live-client changes,
automatic network setup or automatic download are intended. With separate approval,
Prepare sets the current-user CACHEFOLDER to the parent of tq-offline (which
contains ResFiles), recording the previous value. This setting is shared with
other EVE clients for this Windows user; Restore can restore it if unchanged.

## 3. Play
Run Launch.cmd; select the same tq-offline copy. For a first account enable
signup. Start server, then Play client after
the protocol greeting. Play requires working local TCP at 127.0.0.1, but does not require WAN or IPv6. Use a unique offline-only password. The local client
process arguments may expose that password to local process inspection.
Close client, stop bots if running, stop server gracefully before closing.

## 4. Troubleshooting
- Missing MANIFEST.tsv: run Prepare-Client.cmd or Prepare content.
- Interrupted preparation: retry full preparation or Verify; server startup
  refuses an incomplete marker. Never create an empty manifest.
- Unsupported build or missing ResFiles: obtain the correct complete local copy.
- Missing or altered binaries: extract a fresh verified package, not over a live
  installation. Keep var/windows and backups separately.
- Setup or extraction failure: read the exact stage and local logs/windows.
- Cache path: approve the CACHEFOLDER prompt during Prepare if the current-user
  value does not already point to the sibling ResFiles parent. Keep
  .eveoffline-cachefolder-prior.json for Restore. Verify reports progress while
  scanning the local resource index.

No client data, extracted data, personal logs, saves or tokens should be shared
or committed. See LICENSE.md, LICENSE-additions.md and NOTICE.

If bytecode extraction reports duplicate archive entries, the Windows tool selects the final entry as the original extractor does on Windows. Unsafe or linked members still stop preparation with their exact names. No client files or saves are changed by extraction.

## Integrated launcher (recommended)

Run Launch.cmd directly from a validated extracted preview. Browse to the separate tq-offline folder, enable new local accounts for the first login, and select **Setup & start server**. Approve the client-copy and shared resource-cache changes separately. The launcher shows bounded live setup/server logs and starts the server only after preparation and content validation pass. Enter a local account and password, then select Play client when the server is ready. For subsequent sessions use Start server; use Prepare / repair client, Plan, Verify, Restore or Rebuild content only for maintenance. The command-line tools remain supported. The package is a development preview, not a fully qualified release.

## Native Python content dependencies

The current preview bundles SHA-256-pinned pefile 2024.8.26 and capstone 5.0.9 Windows x64 wheels. Setup.cmd probes the real native DLL and content reader imports. Preparation uses an isolated temporary wheel tree and needs neither pip nor Internet access on the player PC. Use 64-bit Python 3.11+ with Tkinter; CI currently validates Python 3.13. Source-only maintainers can explicitly run `py -3 -I tools/windows/content_dependencies.py --download` to fetch the pinned wheels. No packages are installed globally. If a previous extraction failed, retry preparation and keep all original client backups and existing saves.

### First login / account not found

Local account creation is enabled by default in the launcher for the current loopback-only run. Keep **Allow new local accounts** checked when creating an account; uncheck it before starting the server to restrict logins to existing accounts. If an older build logs `no such account, and this listener does not sign up`, stop the server and enable the checkbox before restarting. No content re-extraction is necessary. Use the same local credentials on later sessions, and preserve var/windows.

## R1.0 – Normal-world administration

1. Extract the latest successful Windows preview and run Setup.cmd; keep your existing saves and original client backups. On first use select your pinned separate client and prepare content with Launch.cmd. Already verified matching bundles can be reused.
2. In Launch.cmd leave **Experimental dev world** unchecked and tick **Production administration (normal world, no dev cheats)**. Enable local signup only if creating a new account. Start server.
3. Select Open dashboard (127.0.0.1:8090) and Open control directory. Paste the private admin.token into the dashboard login; do not share it. Use normal gameplay with Play client.
4. Monitor pilots, systems and ticks, broadcast and save. The dashboard explicitly disables dev bot spawning in this mode. For experimental bots only, stop the normal world and start the separate Dev World, then Start bots. Never migrate dev saves into the normal world.
5. Close the client, stop any dev worker, and stop the server normally. Normal and dev worlds have separate saves and private control directories. See goal.md for R1.1 production bot progression work.

### First local administrator

When normal-world signup is enabled, the launcher opts into first-local-admin. Only the first new human account on a normal world with an actual loopback peer becomes GM; later users remain players. Existing worlds are unchanged. To grant an existing trusted owner, stop all server/worker processes and use offline `eve-offline-server.exe --world <normal-world.dat> --grant <username> gm`. Do not tunnel initial signup. The browser still requires its separate private admin.token. Agency diagnostics log agent rows and station/system counts.

### Production miner preview

Start Production administration (not Dev World), Start bots, open the dashboard and enter a new 3–16 letter group name, e.g. Miner. Spawn creates one ordinary miner; developer fields are disabled. Despawn preserves assets; the 20-account limit includes stopped bots. Reusing group names and automatic bot restoration are not implemented yet. A failed relay may leave a created account; do not delete saves. This is a bounded preview, not the final roster manager.

Developer and production dashboard now use separate forms. The top status must say Developer world to edit side, role, count, skills, hull and system. In production, use New miner for a new identity or Restart existing miner only after despawn and the pilot is offline. Existing character and assets are preserved; a new private login is issued. If a group still exists in the worker, despawn it before retrying. Routine local connection resets are summarized once per minute; protocol and remote errors remain visible. For an Agency spinner, open Security Agents and save the server log covering the click, including [agents] and [svc] UNANSWERED lines; redact tokens/passwords. No confirmed Agency repair yet.

For a stuck Agency view, the next server build reports `[client-error]` with exception class and up to six source frames from client alerts, deduplicated per server run. It deliberately omits raw exception messages and locals. Reopen Agency > Agents & Missions > Security Agents and collect the server log including these entries. If no matching entry appears, local client logs or targeted bytecode analysis are still required. The NPC corporation/faction name and ticker lookups now use the installed NPC content catalogue. No new client patch or content generation is required for this server-only change.

### Agency diagnostics and CI downloads

For stuck Agency pages, select **Agency diagnostics** before starting the server, reproduce the issue, close the client and stop the server. Open **Agency logs** for the private client logs and captures. The native preview includes `evecap.exe`; see [Agency compatibility](docs/guides/windows-agency-compatibility.md) for offline decoding instructions. Diagnostics are opt-in; the native Agency repair is not yet proven.

On GitHub Actions, ordinary pushes run targeted checks only; they intentionally do not produce a ZIP. Manually run Windows 11 native preview with preview enabled (the default), or use a `windows-preview:` commit subject to request packaging on push. The summary reports the selected mode and links the uploaded artifact when available. Extract the inner ZIP and retain its SHA-256 sidecar. Full qualification is separate.

### Agency locator field and local portraits

The 3720952 native agent card error `AttributeError: isLocatorAgent` has a server-side alias fix. Retest in a fresh client session; no re-extraction or save reset for the field change. For an existing local portrait collection, see the [Agency guide](docs/guides/windows-agency-compatibility.md) for the read-only local library check and optional HTTP service. The native client portrait binding is not yet verified.

The **Agent portraits (local library)** launcher panel now supports Browse, Check coverage, Remember, automatic server-linked service start/stop, and Preview matched image. No separate terminal required. Port 8091 is loopback only. See the Agency guide for supported filenames and native-client integration limitations.

### Player portraits and cosmetic controls

Native Security Agent Finder and NPC images were confirmed by the operator. New characters now have recognized creator appearance data preserved by the server; old missing creator data is not reconstructed. The portrait panel includes owned player IDs from the selected stopped world, and can serve matching local files. Native rendering still needs testing. Use Inspect client contracts to locate candidate client portrait and overlay modules. Hide Carbon.io is disabled pending a verified cosmetic setting; networking is unchanged.

### Experimental Rust launcher migration

On the `windows11-rust-launcher` development branch, the preview includes `eve-launcher.exe`, a std-only native launch-policy core. The existing GUI uses it when **Use native Rust launch core** is selected and compares every plan against the existing policy before starting the real server or worker. Uncheck it to use the legacy planner. Setup checks both native binary integrity and 18 synthetic policy cases, including developer-mode refusal and Unicode paths. No extra background helper process. The GUI, portrait service, client preparation and process supervision still use Python. See [migration plan](docs/guides/windows-rust-launcher.md).

The Rust development branch additionally offers **Experimental Rust process supervisor (server and bots)**, off by default. The native supervisor owns the child handle, passes the actual child PID to existing listener checks, and uses the standard cooperative stop marker. The Python client and setup controls are unchanged. Real Windows server/bot lifecycle validation remains required; use the existing fallback if needed.

The experimental Rust branch now includes an optional **Experimental Rust portrait index** checkbox. It uses bounded header/trailer checks and passes its read-only index to the existing exclusive loopback portrait listener. On scan failure the launcher uses the legacy index and reports the fallback. Native supervisor handshake failures request normal stop and retain diagnostic text. Both experimental features remain optional pending Windows testing.

Experimental Rust settings and Windows verification now preserves the existing launcher JSON files and reuses the server's private ACL implementation. It checks local listener ownership before readiness and client launch. Native settings/verification are opt-in, and the original GUI remains available. No live acceptance has been performed.

The Rust branch offers an optional **Experimental Rust client supervisor** for the verified pinned offline client. Client preparation remains in the existing tools. It does not change the server/bot cooperative shutdown policy. The native credential frame is not saved. Live parity testing is deferred until the full feature migration.

### Dark launcher interface (Rust development branch)

Launch.cmd now opens a dark tabbed interface: Play & server, Client setup, Bots & admin, Portraits and Runtime & diagnostics. Session status and logs stay visible across all tabs. All existing controls and confirmations are retained. The GUI still uses Tkinter while the Rust runtime migration continues; native GUI toolkit selection and live acceptance remain open.

Use **End session** on Play & server to request ordered shutdown. Close your client normally when prompted; the launcher then stops bots, saves/stops the server, and releases the portrait service. Cancel stops future steps only, and never undoes a stop already requested. Existing manual controls remain.

The experimental Rust portrait option now runs one native HTTP response worker per session, behind the existing exclusive loopback socket. The launcher reports the engine status and falls back on worker failure. No image or save files are modified.

An optional **Experimental integrated Rust session** now owns server, bot and client processes together. It retains verified preflight, refuses out-of-order server stops, and requests ordered shutdown on GUI pipe loss. The existing separate supervisors remain available. This does not yet replace the Python GUI or exclusive portrait socket.

Native verification now uses the Rust readiness command. If the integrated controller cannot confirm its child exits, new sessions and maintenance are locked until the launcher is closed. Inspect Task Manager and logs and confirm old processes are stopped before reopening.

Native verification now includes read-only Rust content bundle integrity checks before server startup. Client source provenance and client preparation continue using the established tools. Native integrity failure blocks startup.

Native verification also validates selected-client source provenance before starting the server and before play, including archive fingerprint, unpacked bytecode and resource index. The exact client patch verification and maintenance tools remain unchanged.

Native verification now checks prepared client files, original backups, canonical archive contents and resource file sizes. Existing client preference and CACHEFOLDER checks remain mandatory; preparation/repair/restore tools are unchanged.

Native play verification now includes client preferences and read-only CACHEFOLDER verification, then returns the compiled launch configuration. It no longer invokes the Python patcher for normal play verification. The GUI and explicit client maintenance remain transitional.

The experimental native verification option now also enables native maintenance planning, native Verify, and backup-based native original-file restoration. The existing consent and hard-link checks, preference/cache restoration, and preparation tools remain. Keep all original backups; if restoration is interrupted, rerun Plan before proceeding.

Native verification also selects native inert bytecode extraction during preparation. The existing extraction lock, staging, provenance checks and content section tools remain. Unsupported native archive forms can be inspected using the legacy option; no incomplete stage is published.
