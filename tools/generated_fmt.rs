use std::path::Path;
use std::process::Command;

/// Formats generated sources so that regenerating keeps `cargo fmt --all --
/// --check` clean. rustfmt reads the repository `rustfmt.toml`; `--edition`
/// matches what `cargo fmt` passes for the generated crates (edition in their
/// Cargo.toml). Run from the repository root, like the generators.
pub fn format_generated_files(paths: &[&Path]) {
    let status = Command::new("rustfmt")
        .args(["--edition", "2021"])
        .args(paths)
        .status()
        .unwrap_or_else(|err| panic!("could not run rustfmt on generated files {paths:?}: {err}"));
    assert!(status.success(), "rustfmt failed on generated files {paths:?}");
}
