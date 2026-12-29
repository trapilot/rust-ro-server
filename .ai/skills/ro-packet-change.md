---
name: ro-packet-change
description: Add or change a network packet across rust-ro-server and rust-ro-client (packets_db, code generation, server handler, client network). Use for any task that touches the wire protocol.
config:
  scope: workspace
  tags:
    - ro
    - packets
    - protocol
---

Packets are generated, never hand-written.

- Definition: `rust-ro-server/tools/packets/packets_db`
- Generator: `cargo run -p tools --bin packets-tool`, run from the `rust-ro-server/` root (it uses relative paths)
- Output: `rust-ro-server/lib/packets/src/` (generated; never edit by hand, never read in full)

## Steps

1. Find the packet in `packets_db` (grep by name or hex id). Note `#V RANGE`
   version bands. For pre-2010 "junk era" packets, follow `rust-ro-client/docs/internal/packets.md`
   ("The rule"): rAthena flat-PACKETVER `clif_packetdb.hpp` is the authority, not Hercules.
2. Edit `packets_db`, run the generator, commit the regenerated files together with the db change.
3. Server side: handler + GameEvent + service (skill `ro-server-conventions`).
4. Client side: decoding in `lib/network/src/handler.rs` -> `GameEvent`; encoding via a
   `build_*_packet` re-exported from `lib/network`.
5. Tests (Risk T1, skill ro-tdd; contract tests are written by RO Coder from RO Architect's protocol spec): in the Red commit, a `lib/packets`
   serialize/deserialize test per changed packet at 20120307, a
   client test that the decoded packet yields the right `GameEvent`, and for new decoders a
   truncated payload that must not panic. Then the server unit test for the service.
6. Build both repos. The client compiles the server's `lib/packets` from the sibling checkout, so a
   server-side packet change is only proven when the client also builds.

## Delivery

Two PRs, server first. The client PR description links the server PR and says it must merge after it.
For a custom packet of this project (not in any RO client), pick an id not used by any version band and document it in the PR.
