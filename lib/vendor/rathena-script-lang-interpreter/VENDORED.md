# rathena_script_lang_interpreter (vendored)

- Upstream: https://github.com/nmeylan/rathena-script-lang-interpreter
- Revision: a0fdf00a79a7ba4dc606651730071bf3cec3bf65
- Copied: 2027-01-01
- License: no LICENSE file in upstream at this revision.

## Removed from upstream
`bin/` (ANTLR jars, ~5.8 MB), `.cargo/`, `Cargo.lock`, `rust-toolchain.toml`, `rathena-command.txt`, `README.md`, `.gitignore`,
`tests/performance_test.rs`, `tests/small_script_benchmark.rs`, the `[[bench]]` target and the `criterion` dev-dependency.

## Local changes
- `Cargo.toml`: `antlr-rust` is the path dependency `../antlr-rust`; `serde`, `bitcode`, `fastrand` come from the workspace (same versions; `serde` adds `rc`).
- `src/lang/array.rs` `global_name()` and `src/lang/thread.rs` using `global_name()` for get/set/removeitems on global arrays (`$`-suffix global string array fix, fork commit `ea5fe09d`); tests `tests/global_variables_test.rs`, `tests/common/mod.rs`.

## Regenerating the parser
`src/parser/` is generated from `RathenaScriptLang.g4` with the ANTLR4 Rust-target jar built from upstream
`nmeylan/antlr4rust` (see the upstream repository at the revision above, `bin/`, for the jars that were removed here).
