# testcontainers (vendored)

- Upstream: https://github.com/nmeylan/testcontainers-rs (fork of https://github.com/testcontainers/testcontainers-rs, adds `Cli::with_reuse()`)
- Revision: 9c2e0812c47160950f2cc85b0b612e3e5aed7ab0 (crate directory `testcontainers/`, version 0.15.0)
- Copied: 2026-12-23
- License: MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-Apache-2.0`)

## Removed from upstream
`tests/`, `testimages/`, `clients/http.rs`, `watchdog.rs`, `core/container_async.rs`, all code behind the `experimental` and `watchdog` features,
those features and the optional deps `async-trait`, `bollard`, `conquer-once`, `signal-hook`, `tokio`; original dev-dependencies;
CHANGELOG, CONTRIBUTING, DESIGN_PRINCIPLES, dprint.json, README, CI files.

## Local changes
- `src/lib.rs`: `images` is `pub mod` so the Postgres image is reachable as `testcontainers::images::postgres`.
- `src/images/postgres.rs`: ported from `testcontainers-modules` 0.2.1 `src/postgres/mod.rs`
  (MIT OR Apache-2.0, https://github.com/testcontainers/testcontainers-rs-modules-community), with its original tests plus a Docker-free definition test.
  The `testcontainers-modules` dependency is dropped.
- `src/clients/cli.rs`: test-only `pretty_env_logger::try_init()` call removed (dev-dependency dropped).
- `src/clients/cli.rs`: `should_not_delete_container_and_reuse_it_if_cli_is_create_with_reuse` is `#[ignore]` (needs the `simple_web_server` image from upstream `testimages/`, not vendored).
- `Cargo.toml`: dev-dependency `postgres` (for the ported tests).
- `Cargo.toml`: `[lib] test = false, doctest = false` so `cargo test` skips these Docker-bound upstream tests; run them with `cargo test -p testcontainers --lib`.
