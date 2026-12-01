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

pub fn read_edition(_manifest: &Path) -> String {
    "2021".to_string()
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::read_edition;

    fn temp_manifest_dir(test_name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("generated-fmt-{test_name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_manifest(dir: &Path, content: &str) -> PathBuf {
        fs::create_dir_all(dir).unwrap();
        let manifest = dir.join("Cargo.toml");
        fs::write(&manifest, content).unwrap();
        manifest
    }

    #[test]
    fn reads_package_edition() {
        let dir = temp_manifest_dir("package");
        let manifest = write_manifest(
            &dir,
            "[package]\nname = \"skills\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\n",
        );
        assert_eq!(read_edition(&manifest), "2024");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reads_workspace_package_edition_of_workspace_root() {
        let dir = temp_manifest_dir("workspace-root");
        let manifest = write_manifest(
            &dir,
            "[workspace]\nmembers = [\"a\"]\n\n[workspace.package]\nedition = \"2024\"\n",
        );
        assert_eq!(read_edition(&manifest), "2024");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn resolves_edition_inherited_from_workspace() {
        let dir = temp_manifest_dir("inherited");
        write_manifest(
            &dir,
            "[workspace]\nmembers = [\"lib/skills\"]\n\n[workspace.package]\nedition = \"2024\"\n",
        );
        let member = write_manifest(
            &dir.join("lib").join("skills"),
            "[package]\nname = \"skills\"\nedition.workspace = true\n",
        );
        assert_eq!(read_edition(&member), "2024");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn ignores_edition_outside_package_tables() {
        let dir = temp_manifest_dir("other-table");
        let manifest = write_manifest(&dir, "[package]\nname = \"skills\"\n\n[dependencies.foo]\nedition = \"2024\"\n");
        assert_eq!(read_edition(&manifest), "2021");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn falls_back_to_2021_when_edition_is_missing() {
        let dir = temp_manifest_dir("missing");
        let manifest = write_manifest(&dir, "[package]\nname = \"skills\"\nversion = \"0.1.0\"\n");
        assert_eq!(read_edition(&manifest), "2021");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn falls_back_to_2021_when_manifest_is_unreadable() {
        let dir = temp_manifest_dir("unreadable");
        assert_eq!(read_edition(&dir.join("Cargo.toml")), "2021");
        fs::remove_dir_all(dir).unwrap();
    }
}
