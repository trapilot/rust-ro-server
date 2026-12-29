---
name: ro-server-conventions
description: Architecture rules and how-tos for rust-ro-server (game loop, services, packets handlers, bitflags, tests). Use whenever you change code under rust-ro-server/server or rust-ro-server/lib.
visibility: workspace
visible-to:
  - workspace-members
config:
  scope: workspace
  tags:
    - ro
    - server
    - rust
    - sqlx
---

Source of truth is `rust-ro-server/CLAUDE.md`. This is a condensed checklist.
If they disagree, CLAUDE.md wins.

## Architecture in one breath

Single unified server (login/char/map). Message passing, not shared locks.
- `game_loop.rs`: the one main loop, 40 ms tick. Work per tick must stay < 20 ms.
- `map_instance_loop.rs`: one loop per map instance (mobs, NPC interaction).
- `persistence.rs`: deferred DB writes.
- `client_notification_thread` in `server/src/server/mod.rs`: routes packets to sockets.
- `state/server.rs`: server state, mutated unsafely. Only touch it from the game loop.

## Layers

`request_handler/` (parse + route) -> `GameEvent` (`model/events/game_event.rs`)
-> `game_loop.rs` -> `service/*` (business logic) -> `repository/*` (sqlx, raw SQL).
Outbound packets: `Notification` enum (`model/events/client_notification.rs`) sent
through `client_notification_sender`.

## Handling a new packet (copy this order)

1. `request_handler/mod.rs`: add a `downcast_ref` branch for the packet.
2. Add `pub fn handle_<description>(server: &Server, context: Request)`.
3. Add a `GameEvent` variant; if more than one argument, add an args struct
   (usually `char_id: u32` + packet fields except `packet_id`, `raw`, `*_raw`).
4. Handle the event in `game_loop.rs`. Get the character with
   `server_state_mut.characters_mut().get_mut(&args.char_id).unwrap()`.
5. Put logic in a service: `pub fn x(&self, server_ref: &Server, runtime: &Runtime, character: &mut Character, args: XArgs)`.
6. Send packets with `self.client_notification_sender.send(Notification::Char(CharNotification::new(character.char_id, packet.raw)))`
   `.unwrap_or_else(|_| error!(...))`.
7. Test the service in `server/src/tests/`, Red commit first (skill `ro-tdd`).

## Bitflags

Enum in `lib/models/src/enums/`, `#[derive(WithMaskValueU64)]` (or U32/U16/U8),
first variant `#[mask_value = 1]`. Never write raw hex for flags; combine with
`.as_flag() | .as_flag()`.

## Code style

- Reuse before creating. No new file unless you can say why an existing one cannot be extended.
- Comments only explain *why*, never *what* (`.claude/rules/comments.md`). Do not delete old comments.
- Configuration entries go in `lib/configuration`; game data lives in `config/*.json`.
- DB schema lives in `db/*.sql`; add a new migration-style `.sql` file, never edit `pg.sql` history silently.
- Pre-renewal (pre-re) mechanics only, unless the spec says otherwise.
- Tests: every service change gets a unit test (`--features unit_tests`); the full rules are in skill `ro-tdd`.
