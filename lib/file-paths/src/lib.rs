//! Every file path the server and its tools load, in one place.
//!
//! Static values are relative to the repository root (the working directory
//! the server and tools run from) and carry no `./` prefix.

use std::path::{Path, PathBuf};

#[macro_export]
macro_rules! paths {
    ($($name:ident = $value:literal;)*) => {
        $(pub const $name: &str = $value;)*

        pub const ALL: &[&str] = &[$($value),*];
    };
}

pub fn all_static_paths() -> Vec<&'static str> {
    const MODULES: &[&[&str]] = &[config::ALL, script::ALL, map::ALL, db::ALL, tools::ALL];
    MODULES.iter().flat_map(|m| m.iter().copied()).collect()
}

pub fn at(root: impl AsRef<Path>, rel: &str) -> PathBuf {
    root.as_ref().join(rel)
}

pub fn at_str(root: &str, rel: &str) -> String {
    at(root, rel).to_string_lossy().into_owned()
}

pub mod config {
    crate::paths! {
        CONFIG = "config.json";
        CONFIG_TEMPLATE = "config.template.json";
        STATUS_POINT_REWARD = "config/status_point_reward.json";
        STATUS_POINT_RAISING_COST = "config/status_point_raising_cost.json";
        EXP = "config/exp.json";
        JOB = "config/job.json";
        SKILL = "config/skill.json";
        SKILL_TREE = "config/skill_tree.json";
        ITEMS = "config/items.json";
        MOBS = "config/mobs.json";
        SIMULATOR_DIR = "config/simulator";
    }
}

pub mod script {
    crate::paths! {
        NATIVE_FUNCTIONS = "native_functions_list.txt";
        NPC_DIR = "config/npc";
        CUSTOM_CONF = "scripts_custom.conf";
        WARPS_CONF = "scripts_warps.conf";
        MONSTERS_CONF = "scripts_monsters.conf";
    }
}

pub mod map {
    use std::path::{Path, PathBuf};

    crate::paths! {
        CACHE_DIR = "config/maps/pre-re";
        CACHE_EXT = ".mcache";
    }

    pub fn cache_file_name(map_name: &str) -> String {
        format!("{map_name}{CACHE_EXT}")
    }

    pub fn cache_file(dir: &Path, map_name: &str) -> PathBuf {
        dir.join(cache_file_name(map_name))
    }

    pub fn name_from_cache_file(file_name: &str) -> &str {
        file_name.strip_suffix(CACHE_EXT).unwrap_or(file_name)
    }
}

pub mod db {
    crate::paths! {
        PG_SCHEMA = "db/pg.sql";
        ALTER_ITEMDB_SCRIPT = "db/alter_itemdb_add_script_compilation_result_column.sql";
        TEST_ACCOUNT = "db/test_account.sql";
        DOCKER_CREATE_ROLE = "docker/volumes/create_role.sql";
        DOCKER_INIT = "docker/volumes/init.sh";
    }
}

pub mod tools {
    crate::paths! {
        ACCOUNT_SETUP_CHARACTERS = "tools/account-setup/characters.json";
    }
}

pub mod debug {
    pub fn session_dump(session_id: impl std::fmt::Display) -> String {
        format!("target/session_{session_id}.json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    const REPO_ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

    #[test]
    fn every_declared_path_is_enumerated() {
        let source = include_str!("lib.rs");
        let declarations = source.split("#[cfg(test)]").next().unwrap();
        let declared = declarations.lines().filter(|l| l.contains(" = \"")).count();
        let enumerated = all_static_paths();
        assert_eq!(declared, enumerated.len(), "a paths! module is missing from all_static_paths()");

        let mut sorted = enumerated.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), enumerated.len(), "duplicate path in registry");
    }

    #[test]
    fn cache_file_name_appends_ext() {
        assert_eq!(map::cache_file_name("prontera"), "prontera.mcache");
    }

    #[test]
    fn cache_file_joins_dir() {
        assert_eq!(map::cache_file(Path::new("d"), "x"), PathBuf::from("d/x.mcache"));
    }

    #[test]
    fn name_from_cache_file_strips_ext_only_when_present() {
        assert_eq!(map::name_from_cache_file("geffen.mcache"), "geffen");
        assert_eq!(map::name_from_cache_file("geffen"), "geffen");
    }

    #[test]
    fn session_dump_formats_id() {
        assert_eq!(debug::session_dump(42), "target/session_42.json");
    }

    #[test]
    fn at_empty_root_is_identity() {
        assert_eq!(at("", config::ITEMS), Path::new("config/items.json"));
    }

    #[test]
    fn at_str_prefixes_root() {
        assert_eq!(at_str("..", script::NATIVE_FUNCTIONS), "../native_functions_list.txt");
    }

    #[test]
    fn static_paths_are_repo_relative() {
        let paths = all_static_paths();
        assert!(!paths.is_empty());
        for path in paths.into_iter().filter(|p| *p != map::CACHE_EXT) {
            assert!(
                !path.starts_with('/') && !path.starts_with("./") && !path.starts_with("../"),
                "{path}"
            );
            assert!(!path.contains('\\'), "{path}");
        }
    }

    #[test]
    fn declared_paths_exist_in_repo() {
        let must_exist = [
            config::CONFIG_TEMPLATE,
            config::STATUS_POINT_REWARD,
            config::STATUS_POINT_RAISING_COST,
            config::EXP,
            config::JOB,
            config::SKILL,
            config::SKILL_TREE,
            config::ITEMS,
            config::MOBS,
            config::SIMULATOR_DIR,
            script::NATIVE_FUNCTIONS,
            script::NPC_DIR,
            map::CACHE_DIR,
            db::PG_SCHEMA,
            db::ALTER_ITEMDB_SCRIPT,
            db::TEST_ACCOUNT,
            db::DOCKER_CREATE_ROLE,
            db::DOCKER_INIT,
            tools::ACCOUNT_SETUP_CHARACTERS,
        ];
        for path in must_exist {
            assert!(Path::new(REPO_ROOT).join(path).exists(), "{path} is missing in the repo");
        }
        for conf in [script::CUSTOM_CONF, script::WARPS_CONF, script::MONSTERS_CONF] {
            assert!(
                Path::new(REPO_ROOT).join(script::NPC_DIR).join(conf).exists(),
                "{conf} is missing in the npc dir"
            );
        }
    }

    const FORBIDDEN: &[&str] = &[
        "\"config/",
        "\"./config",
        "\"../config",
        "native_functions_list.txt\"",
        ".mcache\"",
        "\"config.json\"",
        ".sql\"",
        "\"db/",
        "\"target/session",
    ];
    const SKIPPED_DIRS: &[&str] = &["lib/file-paths", "lib/packets", "lib/skills", "server/src/tests"];

    fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                collect_rs_files(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    #[test]
    fn no_path_literal_outside_registry() {
        let root = Path::new(REPO_ROOT).canonicalize().unwrap();
        let mut roots = vec![root.join("server/src"), root.join("tools")];
        for lib in std::fs::read_dir(root.join("lib")).unwrap().flatten() {
            roots.push(lib.path().join("src"));
        }
        let mut files = Vec::new();
        for r in roots {
            collect_rs_files(&r, &mut files);
        }
        assert!(files.len() > 20, "scan found only {} files", files.len());

        let mut violations = Vec::new();
        for file in files {
            let rel = file.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
            if SKIPPED_DIRS.iter().any(|d| rel.starts_with(d)) {
                continue;
            }
            let content = std::fs::read_to_string(&file).unwrap();
            let production = content.split("#[cfg(test)]").next().unwrap();
            for (idx, line) in production.lines().enumerate() {
                if line.trim_start().starts_with("//") {
                    continue;
                }
                if FORBIDDEN.iter().any(|f| line.contains(f)) {
                    violations.push(format!("{rel}:{}: {}", idx + 1, line.trim()));
                }
            }
        }
        assert!(
            violations.is_empty(),
            "path literals outside file-paths:\n{}",
            violations.join("\n")
        );
    }
}
