# Windows 11 native port

Branch: windows11-port. Scope: Windows 11 x64, offline/local play first.
No CI/CD additions or activation; no PR until the owner requests it.
Preserve the Linux workflow, dependency allowlist, lock and digests.
Never distribute client files, extracted data, credentials or saves.

## Milestones

- [x] M1 repository and toolchain audit; branch based on 85c9dea5.
- [x] M1 native offline Cargo build entry point and portable digest ordering.
- [x] M1 prevent Windows process termination during stale-content cleanup.
- [ ] M1 validate actual MSVC release build and full tests using verified apt registry.
- [ ] M2 native extraction and complete pinned bundle check on Windows.
- [ ] M2 audit Rust persistence, locks, networking and other OS-dependent paths.
- [x] M3 experimental GUI launcher, account input, loopback server lifecycle and client launch parameters (source only).
- [ ] M3 run synthetic launcher tests and Windows end-to-end lifecycle validation.
- [ ] M3 verify Windows client isolation (including helpers, DNS, IPv6 and no egress).
- [ ] M3 human test on a personally installed, separately prepared pinned client.
- [ ] M4 bot controls, second client and LAN (only after isolation and security validation).
- [ ] M4 portable distribution, documented manual smoke tests and release validation.

A source change is not a successful build or verified gameplay. Do not mark
those checks complete without actual evidence. No assumptions about the live
client build: use tools/builds.tsv and the existing manifest checks.
