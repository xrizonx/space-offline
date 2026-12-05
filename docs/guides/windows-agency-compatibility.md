# Agency offline compatibility R1

The first source milestone records both sides of the offline session with the existing protocol capture and documented client file logging. The opt-in checkbox is off by default and the launcher passes no diagnostic flags unless selected before server start. The new diagnostic directory is prepared by the existing Windows private ACL helper and has separate `client` and `capture` subdirectories. It is separate from administration credentials and world files. The launcher does not upload or remove these logs.

## Reproduction

1. Use your separately prepared client for pinned build 3720952. Start the server with **Agency diagnostics** selected.
2. Log in, open Agency > Agents & Missions > Mission Agents > Security Agents. Also compare the station Agents tab and the other mission agent categories.
3. Record whether cards load, what station/system you are in, and whether an agent conversation works. Close the client and stop the server normally.
4. Select **Agency logs**. Review the client log for the first traceback during Agency initialization; correlate it with the capture. Both may contain personal or sensitive information; redact before sharing. Never commit client files, captures or logs.
5. On a source build, the existing `evecap` binary accepts `FILE --alerts` and `FILE --triage`. Its output may include locals. Do not publish raw output.

## Repair acceptance criteria

- Real client rendering, not just `GetAgents` returning successfully.
- Correct local data contracts; no invented successful CDN payload or global exception suppression.
- Correct Security, Mining, Distribution, Career agent filtering and agent conversation. Existing mission and standings logic remains authoritative.
- Later Agency categories tested separately, with explicit unavailable states for unsupported activities.
- No world reset, no changes to the live client copy, no new external requests, no redistributed client data.

The confirmed repository exceptions from earlier investigation are candidates, not proof of the spinner's cause. R1.0 adds instrumentation; R1.1 onward remains unverified until actual client evidence is available.

## Decode captures without a compiler

New previews include the same native Rust `evecap.exe` used by the server project. Setup validates its receipt hash and checks its command help. From the extracted preview root in PowerShell (set the file to the actual private session capture):

```powershell
$decoder = '.\out\windows-build\x86_64-pc-windows-msvc\release\evecap.exe'
$capture = 'C:\path\to\private\capture\session.evecap'
& $decoder $capture --triage
& $decoder $capture --alerts
& $decoder $capture --calls
```

Only decode trusted local captures. The output can include client locals or other sensitive data. Review/redact before sharing. The decoder is read-only; these commands do not contact a server, patch the client or modify the world.

## Confirmed Agency card failure (3720952)

Operator's client log at 07:03:11 UTC on 2026-12-05 reports `AttributeError: isLocatorAgent` from `agencyNew/contentPieces/agentContentPiece.py` line 110 while constructing an agent card. The server previously exposed only `isLocator`. The new response appends the exact `isLocatorAgent` alias with the same boolean value on every row. No existing field is removed. Restart the server and client with the new build (a new client session reloads the agent rowset), then retest the same Security Agents view, all other agent categories and station conversation. No content extraction, client patch, or world reset is required for this server-side field change. Separate Flatbuffer 404s remain open.

## Reuse an existing portrait library (experimental)

Copy or select a local folder containing images you are entitled to reuse. Do not upload them to GitHub. The read-only library indexes files with names such as `3020089.jpg`, `3020089_128.jpg`, `3020089_256.png`, or numeric ID folders containing a size filename, e.g. `3020089/128.jpg`. Numeric IDs must appear in the installed `agents/agents.tsv`; duplicate keys are excluded, linked paths are refused/skipped, and files larger than 8 MiB or with incorrect signatures are not served. No file is copied or renamed. Run from the preview root:

```powershell
py -3 -I tools/windows/portrait_library.py --root 'F:\Portraits' --check
py -3 -I tools/windows/portrait_library.py --root 'F:\Portraits' --serve
```

The optional loopback-only service uses port 8091 by default; stop it with Ctrl+C. Check a known agent and available size at `http://127.0.0.1:8091/Character/3020089_128.jpg` or `http://127.0.0.1:8091/characters/3020089/portrait?size=128`. The legacy URL requires a matching image format; missing IDs return 404. No external network fetch or cache mutation. These routes are compatibility candidates, not evidence of the native client's exact request. The current client has no supplied image-server URL (see phone-home reference); its native endpoint/cache contract must be verified before wiring this service into launch or changing any client bytecode. The library itself is useful for inspecting coverage and future dashboard integration. If your previous project uses a different naming scheme, provide a small listing (filenames only) and we can add an explicit adapter.

### Launcher integration (preferred)

Open Launch.cmd and find Agent portraits (local library). Browse to the collection; Check coverage scans against installed agents and reports matched, missing, duplicate, invalid and unmatched files. Tick Start portrait service with game server and select Remember to keep the folder and opt-in preference. Start or Setup & start server automatically scans and opens the loopback service. The Preview matched image button opens a sample in your browser. The service stops after the game server exits; an unavailable folder or busy port is reported without preventing gameplay. Only the local folder and enabled preference are persisted in var/windows/portrait-settings.json. This does not yet change the native client's image-server configuration or cache; the browser preview validates the library route, not in-game rendering.

### 2026-12-05 native acceptance and player appearance

The operator confirmed 30 Security Agent Finder results with visible NPC portraits. The old trace also recorded repeated GetPaperDollDataBatch returning an empty dict and GetPaperDollPortraitDataFor returning (None, None). CreateCharacterWithDoll discarded both appearance arguments. The new server retains bounded, recognized creator KeyVal/NEWOBJ rows with the world's existing additive delta-format backup behavior and exposes them on the renderer read path. The four row forms and flat portrait settings were cross-checked against [Eden's older build 3662168 protocol research](https://github.com/CJ-SPT/Eden/blob/a3fd7150d62a19cdfe323e68ff6c87da94e8c713/docs/protocol/characters.md), not a native test of 3720952. Unknown shapes are not replayed. Existing pilots created before this feature have no saved original doll; no invented appearance is assigned.

Place a lawfully reusable player JPEG/PNG named by its own character ID (for example 90000001_256.jpg) in the selected portrait library. The launcher now checks owned player IDs from the selected stopped world, separately from NPCs. World files are not edited by the library. Use separate collections for normal and developer worlds if IDs overlap. A newly created pilot appears in the coverage check after stopping/restarting the server. Local HTTP serving is not proof of client rendering. Native creator JPEG cache recovery and endpoint routing still require exact build evidence.

The launcher has **Inspect client contracts**, which scans the selected local code.ccp as inert bytes and writes a local symbol/module report. It never modifies the archive, executes game code, or uploads anything. The Carbon.io hide checkbox is visibly disabled until a verified cosmetic switch is identified; CarbonIO is the networking layer, not something to disable for cosmetic reasons. Review and share only the report if needed. No new client patch is applied by this build.
