use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const FALLBACK_EDITION: &str = "2021";

/// Formats generated sources so that regenerating keeps `cargo fmt --all --
/// --check` clean. rustfmt reads the repository `rustfmt.toml`; `--edition`
/// is the one `cargo fmt` passes, read from the Cargo.toml of the crate owning
/// each file. Run from the repository root, like the generators.
pub fn format_generated_files(paths: &[&Path]) {
    let mut paths_per_edition: BTreeMap<String, Vec<&Path>> = BTreeMap::new();
    for path in paths {
        let edition = match owning_manifest(path) {
            Some(manifest) => read_edition(&manifest),
            None => {
                eprintln!(
                    "warning: no Cargo.toml found for {}, formatting with edition {FALLBACK_EDITION}",
                    path.display()
                );
                FALLBACK_EDITION.to_string()
            }
        };
        paths_per_edition.entry(edition).or_default().push(path);
    }
    for (edition, paths) in paths_per_edition {
        let status = Command::new("rustfmt")
            .args(["--edition", edition.as_str()])
            .args(&paths)
            .status()
            .unwrap_or_else(|err| panic!("could not run rustfmt on generated files {paths:?}: {err}"));
        assert!(status.success(), "rustfmt failed on generated files {paths:?}");
    }
}

/// Edition of the crate described by `manifest`: `[package] edition`, resolving
/// `edition.workspace = true`, or `[workspace.package] edition` for a workspace
/// root. Falls back to 2021 with a warning.
pub fn read_edition(manifest: &Path) -> String {
    let edition = match fs::read_to_string(manifest) {
        Ok(content) => match edition_entry(&content, "package") {
            Some(EditionEntry::Value(edition)) => Some(edition),
            Some(EditionEntry::InheritedFromWorkspace) | None => workspace_edition(manifest),
        },
        Err(err) => {
            eprintln!("warning: could not read {}: {err}", manifest.display());
            None
        }
    };
    edition.unwrap_or_else(|| {
        eprintln!(
            "warning: no edition in {}, formatting with edition {FALLBACK_EDITION}",
            manifest.display()
        );
        FALLBACK_EDITION.to_string()
    })
}

enum EditionEntry {
    Value(String),
    InheritedFromWorkspace,
}

fn owning_manifest(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .skip(1)
        .map(|dir| dir.join("Cargo.toml"))
        .find(|manifest| manifest.is_file())
}

fn workspace_edition(manifest: &Path) -> Option<String> {
    manifest
        .parent()?
        .ancestors()
        .map(|dir| dir.join("Cargo.toml"))
        .filter_map(|candidate| fs::read_to_string(candidate).ok())
        .find_map(|content| match edition_entry(&content, "workspace.package") {
            Some(EditionEntry::Value(edition)) => Some(edition),
            _ => None,
        })
}

// Minimal TOML scan: the tools crate has no TOML parser and only `edition` in a
// known table is needed.
fn edition_entry(manifest: &str, table: &str) -> Option<EditionEntry> {
    let mut current_table = "";
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            current_table = line.trim_start_matches('[').split(']').next().unwrap_or_default().trim();
            continue;
        }
        if current_table != table {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        if key == "edition.workspace" || (key == "edition" && value.starts_with('{') && value.contains("workspace")) {
            return Some(EditionEntry::InheritedFromWorkspace);
        }
        if key == "edition" {
            return value
                .strip_prefix('"')
                .and_then(|value| value.split('"').next())
                .map(str::to_string)
                .map(EditionEntry::Value);
        }
    }
    None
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
    fn qa_resolves_inline_table_workspace_edition() {
        let dir = temp_manifest_dir("qa-inline-table");
        write_manifest(
            &dir,
            "[workspace]\nmembers = [\"m\"]\n\n[workspace.package]\nedition = \"2024\"\n",
        );
        let member = write_manifest(&dir.join("m"), "[package]\nname = \"m\"\nedition = { workspace = true }\n");
        assert_eq!(read_edition(&member), "2024");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn qa_ignores_trailing_comment_and_later_tables() {
        let dir = temp_manifest_dir("qa-comment");
        let manifest = write_manifest(
            &dir,
            "[package] # crate\nname = \"m\"\nedition = \"2024\" # bumped\n\n[package.metadata.x]\nedition = \"2015\"\n",
        );
        assert_eq!(read_edition(&manifest), "2024");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn qa_repository_crates_resolve_to_their_declared_edition() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        assert_eq!(read_edition(&root.join("lib/skills/Cargo.toml")), "2021");
        assert_eq!(read_edition(&root.join("lib/packets/Cargo.toml")), "2021");
    }

    #[test]
    fn falls_back_to_2021_when_manifest_is_unreadable() {
        let dir = temp_manifest_dir("unreadable");
        assert_eq!(read_edition(&dir.join("Cargo.toml")), "2021");
        fs::remove_dir_all(dir).unwrap();
    }
}
