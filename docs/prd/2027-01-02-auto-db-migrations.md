# Automatic database creation and migrations on server start

## Goal and background
`./run.sh` (used by multica) must work against an empty PostgreSQL server: create the database, load the
schema, and apply pending migrations on every start. Today this is manual (`docker/volumes/init.sh` or README steps).
Neither `psql` nor docker can be assumed on the machine, so the server does it itself through `sqlx`.

## Scope
- Create `database.db` when it does not exist.
- Load `db/pg.sql` and `db/test_account.sql` on a fresh database only.
- Apply every new file of `db/migrations/` once, in file name order, on every start.
- `run.sh` creates `config.json` from the template when missing (it is gitignored, so absent in fresh checkouts).

Non-goals: down migrations, checksums, changing `DATABASE_PASSWORD` handling, editing `db/pg.sql`.

## Requirements and acceptance criteria
1. Empty server: database, schema, migrations and seed exist after one start.
2. Second start applies nothing and changes no data.
3. Existing database that predates tracking: `pg.sql` is NEVER run (it starts with `drop schema ... cascade`), seed is
   not run, migrations are applied, existing rows are preserved.
4. A failing migration rolls everything back, logs the file name, and the server exits with code 1.
5. Concurrent starts are serialized.

## Design
New module `server/src/repository/migration.rs`, exposing `pub async fn migrate(configuration: &DatabaseConfig, root: &str) -> Result<(), MigrationError>`,
called from `main.rs` after `check_packetver` and before `PgRepository::new_pg`.

1. Connect to the target database with a dedicated `PgConnection`. On SQLSTATE `3D000`, connect to the `postgres`
   maintenance database, run `CREATE DATABASE "<quoted name>"` (ignore `42P04`/`23505`, a concurrent creation), reconnect.
2. Everything else runs in ONE transaction, starting with `pg_advisory_xact_lock(<constant>)`.
3. Tracking table `rust_ro_migrations.applied(name text primary key, applied_at timestamptz not null default now())`,
   in its own schema because `pg.sql` drops `ragnarok` and PostgreSQL 15+ restricts `public`.
4. Fresh = schema `ragnarok` does not exist. Only then: create role `ragnarok` as `NOLOGIN` if missing (the SQL files use
   `OWNER TO ragnarok`), run `pg.sql`, then `RESET ALL` (the dump empties `search_path`).
5. Run files of `db/migrations/*.sql` absent from the tracking table, sorted by name; record each.
6. Fresh only: run `test_account.sql` last, same order as `docker/volumes/init.sh`.
7. Commit, close the connection.

`pg.sql` contains `COPY ... FROM stdin;` blocks, which `raw_sql` cannot run. A pure function splits a script, line by
line, into `Sql(String)` and `Copy { statement, data }` segments (data ends at a `\.` line; handle CRLF). COPY goes through
`copy_in_raw`. Top-level `BEGIN;` / `COMMIT;` lines are skipped since the runner owns the transaction. Empty or
comment-only segments must not fail.

Migrations must be idempotent, because untracked databases may already contain them.

## Files
- `server/src/repository/migration.rs` (new), `server/src/repository/mod.rs`, `server/src/main.rs`
- `git mv` into `db/migrations/`:
  - `alter_itemdb_add_script_compilation_result_column.sql` -> `0001_...` (same base name)
  - `add_char_camera_table.sql` -> `0002_...`
  - `add_char_temporary_bonus_table.sql` -> `0003_...`, adding `IF NOT EXISTS` to the table and the index
  - `alter_login_user_pass_length.sql` -> `0004_...`
- `lib/file-paths/src/lib.rs`: `MIGRATIONS_DIR = "db/migrations"` replaces `ALTER_ITEMDB_SCRIPT`; fix its tests
- `docker/volumes/init.sh`: loop over `/db/migrations/*.sql` (currently references a missing `add_char_camera.sql`)
- `server/src/tests/common/integration_test.rs`: mount the migrations directory instead of single files
- `run.sh`: copy the template when `config.json` is missing; keep the existing `DATABASE_PASSWORD` line untouched
- `README.md` section 5.2/5.3 and `.ai/skills/ro-server-conventions.md:56`: document `db/migrations/NNNN_name.sql`

## Risks and edge cases
- Data loss: guarded by the schema check; `pg.sql` is unreachable when `ragnarok` exists.
- The configured user needs `CREATEDB` and `CREATEROLE` (or superuser) on an empty server; errors must be explicit.
- Fresh databases get the known `admin/qwertz` GM account, as docker already does. Not suitable for a public server.
- `docker/volumes/init.sh` databases are untracked: the first start replays the idempotent migrations.

## Verification
- `cargo test -p server --bin server migration`, `cargo test -p file-paths`
- `cargo check -p server --bin server --tests --features integration_tests`
- Against a throwaway PostgreSQL cluster: empty server, second start, legacy database with a marker row, broken migration.
