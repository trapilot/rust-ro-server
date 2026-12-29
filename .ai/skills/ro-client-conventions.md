---
name: ro-client-conventions
description: Architecture rules for rust-ro-client (crate boundaries, GameEvent flow, UI windows, renderer). Use whenever you change code under rust-ro-client.
visibility: workspace
visible-to:
  - workspace-members
config:
  scope: workspace
  tags:
    - ro
    - client
    - wgpu
    - game-event
---

Source of truth: `rust-ro-client/docs/internal/*.md`. When code and docs disagree,
the code is right and the doc must be fixed in the same change.

## Crate map

`client` (binary) -> `lib/{renderer, game, network, ui-core, ui-component, formats,
resources, effects, ai, audio, profiling}` + server crates `models`, `packets`
(path deps to `../rust-ro-server`).

## Hard rules

1. **`lib/game` is network-agnostic.** It must never depend on `network` or
   `packets`. `network` depends on `game`, not the reverse. `GameEvent` lives in `lib/game`.
2. **UI never speaks packets.** Widgets emit `GameEvent`; only `handle_ui_events`
   (`client/src/main.rs`) turns them into `build_*_packet` calls.
3. **Inbound:** `dispatch_packet` (`lib/network/src/handler.rs`) -> `Vec<GameEvent>`
   -> `handle_game_events` (`client/src/events/mod.rs`) -> per-domain modules mutate `GameState`.
   Continuous simulation goes in `client/src/game_updates/`, not in event handlers.
4. **Windows never see `GameState`.** They get a `BuildCtx` (`lib/ui-component/src/lib.rs`).
5. **New window:** follow "Adding a new window" in `docs/internal/ui-system.md`
   (constants for textures and `WidgetId`s, struct, `Window` + `InGameWindow`,
   register in `client/src/ui/windows.rs` `REGISTRY`, tests without GPU).
6. Resources are read by their original Korean names from the GRF. Never rename or repack assets.
7. Network thread is a single-threaded tokio runtime (packet trait objects are not `Send`).

## Rendering

wgpu 28 + winit 0.30. Entry `Renderer::render` (`lib/renderer/src/lib.rs`),
client boundary `compose_and_render` (`client/src/scene/mod.rs`), sprite placement
`lib/renderer/src/sprite_projection.rs` + `docs/internal/sprite-projection.md`,
effects in `lib/renderer/src/effect/`. Read `docs/internal/rendering.md` before
touching passes, blending, or depth.

## Verification without a screen

No GPU or assets on the runtime. Use unit tests, `cargo build --workspace --all-targets`,
and the `tools/*-hot` viewers only as compile targets. State clearly in the report
what was not verified visually, and ask a human to check it with real assets.
