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

Close all clients, helpers and servers. Disconnect external networking physically
or use a disconnected VM. This project is local-only; it has no Windows network
jail. Do not reconnect until the client and every helper have closed.

Run Prepare-Client.cmd. Select Plan first, then Prepare and verify with explicit
permission to modify only your separate copy. Keep the original backups. The
tools unpack local bytecode (never execute it), extract content, create the
manifest and verify the full bundle. Use Verify to check an existing preparation.
Restore uses the existing backup-aware restore procedure. No live-client changes,
automatic network setup, automatic download or registry edits are intended.

## 3. Play
Run Launch.cmd; select the same tq-offline copy. For a first account enable
signup. Tick offline confirmation and Start server, then Play client after
the protocol greeting. Use a unique offline-only password. The local client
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
- Cache path: the Windows preparation tool does not alter CACHEFOLDER;
  consult docs/guides/windows11.md for remaining operator checks.

No client data, extracted data, personal logs, saves or tokens should be shared
or committed. See LICENSE.md, LICENSE-additions.md and NOTICE.
