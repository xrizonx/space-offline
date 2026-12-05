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
| Server/client/bot process ownership and safe stop | Existing Python; L2 |
| Log view, status and dashboards | Existing Python; L2 |
| Client folder, remembered preferences, credentials | Existing Python; L3/L4 |
| Private ACL directory verification | Existing Python; L3 |
| Client preparation, repair, restore and content checks | Existing Python; L3/L4 |
| NPC/player portrait library and service | Existing Python; L3 |
| Client contract inspection and disabled Carbon.io option | Existing Python; L4; cosmetic switch unverified |
| Full GUI, rollback and native acceptance | L4/L5 |

The native executable plans commands but never starts them. It emits NUL-delimited UTF-8 arguments; the GUI refuses any mismatch and still owns the actual child handles. No shell parsing or credentials pass through the new binary. The new helper exits after each plan. Use the existing checkbox to fall back before starting a server. It is enabled by default only when the binary exists. Neither the Python GUI nor Python setup requirement has been removed. This release has no verified speed/RAM improvement; measure the final runtime rather than infer from language choice.

CI includes Rust tests, exact cross-language tests for 16 server configurations (including 4 refusals) and 2 bot configurations, and the same tests from an extracted preview. No actual client is launched by CI. Native end-to-end acceptance is mandatory before switching the default launcher.
