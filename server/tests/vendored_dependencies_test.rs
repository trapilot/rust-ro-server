use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

fn manifests(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            if name == "target" || name.starts_with('.') {
                continue;
            }
            manifests(&path, out);
        } else if name == "Cargo.toml" {
            out.push(path);
        }
    }
}

fn lock_package_block(lock: &str, name: &str) -> Option<String> {
    lock.split("[[package]]")
        .find(|block| block.lines().any(|l| l.trim() == format!("name = \"{name}\"")))
        .map(str::to_string)
}

#[test]
fn cargo_lock_has_no_git_sources() {
    let lock = read(&repo_root().join("Cargo.lock"));
    let offenders: Vec<&str> = lock.lines().filter(|l| l.contains("source = \"git+")).collect();
    assert!(offenders.is_empty(), "git sources in Cargo.lock: {offenders:?}");
}

#[test]
fn manifests_have_no_git_dependencies() {
    let root = repo_root();
    let mut files = vec![];
    for dir in ["server", "tools", "lib"] {
        manifests(&root.join(dir), &mut files);
    }
    files.push(root.join("Cargo.toml"));
    let mut offenders = vec![];
    for file in files {
        for line in read(&file).lines() {
            let code = line.trim_start();
            if code.starts_with('#') {
                continue;
            }
            if code.contains("git =") || code.contains("git=") {
                offenders.push(format!("{}: {}", file.display(), line.trim()));
            }
        }
    }
    assert!(offenders.is_empty(), "git dependencies in manifests: {offenders:#?}");
}

#[test]
fn vendored_crates_are_path_packages() {
    let lock = read(&repo_root().join("Cargo.lock"));
    assert!(
        lock_package_block(&lock, "testcontainers-modules").is_none(),
        "testcontainers-modules must not be in Cargo.lock"
    );
    for name in ["rathena_script_lang_interpreter", "antlr-rust", "testcontainers"] {
        let block = lock_package_block(&lock, name).unwrap_or_else(|| panic!("{name} missing from Cargo.lock"));
        assert!(!block.contains("source ="), "{name} must be a path package, found: {block}");
    }
}

#[test]
fn vendored_crates_document_upstream() {
    let vendor = repo_root().join("lib").join("vendor");
    let dirs: Vec<PathBuf> = fs::read_dir(&vendor)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", vendor.display()))
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir())
        .collect();
    assert!(!dirs.is_empty(), "no vendored crates in lib/vendor");
    for dir in dirs {
        let doc = read(&dir.join("VENDORED.md"));
        let has_full_sha = doc
            .split(|c: char| !c.is_ascii_hexdigit())
            .any(|token| token.len() == 40);
        assert!(has_full_sha, "{} VENDORED.md has no full upstream SHA", dir.display());
        let has_license = fs::read_dir(&dir).unwrap().any(|e| {
            e.unwrap().file_name().to_string_lossy().to_uppercase().starts_with("LICENSE")
        });
        let declares_no_upstream_license = doc.contains("no LICENSE file in upstream");
        assert!(
            has_license || declares_no_upstream_license,
            "{} has no LICENSE file and does not document its absence upstream",
            dir.display()
        );
    }
}
