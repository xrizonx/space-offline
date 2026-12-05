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
