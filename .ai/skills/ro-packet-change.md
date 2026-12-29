---
name: ro-packet-change
description: Add or change a network packet across rust-ro-server and rust-ro-client (packets_db, code generation, server handler, client network). Use for any task that touches the wire protocol.
visibility: workspace
visible-to:
  - workspace-members
config:
  scope: workspace
  tags:
    - ro
    - packets
    - protocol
    - "20120307"
---

Packets are generated, never hand-written.

- Definition: `rust-ro-server/tools/packets/packets_db`
- Generator: `cargo run -p tools --bin packets-tool`, run from the `rust-ro-server/` root (it uses relative paths)
- Output: `rust-ro-server/lib/packets/src/` (generated; never edit by hand, never read in full)
- Packet version: **20120307 only**, for both server and client. No other packet version is supported:
  do not add, test or keep other version bands working. If a client config still names another
  packetver (e.g. `config.sample.json` with 20111102), switch it to 20120307.

## Steps

1. Check out both repos (skill `ro-workspace-setup`).
2. Find the packet in `packets_db` (grep by name or hex id). Note `#V RANGE`
   version bands. For pre-2010 "junk era" packets, follow `rust-ro-client/docs/internal/packets.md`
   ("The rule"): rAthena flat-PACKETVER `clif_packetdb.hpp` is the authority, not Hercules.
3. Edit `packets_db`, run the generator, commit the regenerated files together with the db change.
4. Server side: handler + GameEvent + service (skill `ro-server-conventions`).
5. Client side: decoding in `lib/network/src/handler.rs` -> `GameEvent`; encoding via a
   `build_*_packet` re-exported from `lib/network`.
6. Tests (Risk T1, skill ro-tdd; contract tests are written by RO Coder from RO Architect's protocol spec): in the Red commit, a `lib/packets`
   serialize/deserialize test per changed packet at 20120307, a
   client test that the decoded packet yields the right `GameEvent`, and for new decoders a
   truncated payload that must not panic. Then the server unit test for the service.
7. Build both repos. The client compiles the server's `lib/packets` from the sibling checkout, so a
   server-side packet change is only proven when the client also builds.

## Delivery

Two PRs, server first. The client PR description links the server PR and says it must merge after it.
For a custom packet of this project (not in any RO client), pick an id not used by any version band and document it in the PR.
