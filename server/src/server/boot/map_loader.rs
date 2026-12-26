use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::Path;

use models::enums::EnumWithMaskValueU16;
use models::enums::cell::CellType;

use crate::server::model::map::{MAP_EXT, Map};
use crate::server::model::map_item::MapItems;
use crate::server::model::mob_spawn::MobSpawn;
use crate::server::model::script::Script;
use crate::server::model::warp::Warp;

type WarpsBySourceMap = HashMap<String, Vec<Warp>>;

pub struct MapLoader;

struct MapDimensions {
    name: String,
    x_size: u16,
    y_size: u16,
    cell_count: usize,
}

impl MapLoader {
    pub fn load_maps(
        warps: HashMap<String, Vec<Warp>>,
        mob_spawns: HashMap<String, Vec<MobSpawn>>,
        scripts: HashMap<String, Vec<Script>>,
        map_items: &mut MapItems,
        map_dir: &'static str,
    ) -> Result<HashMap<String, Map>, String> {
        let entries = fs::read_dir(map_dir).map_err(|e| format!("cannot read map-cache directory {map_dir}: {e}"))?;
        let mut valid_maps: Vec<MapDimensions> = entries
            .filter_map(|entry| Self::read_map_dimensions(Path::new(map_dir), entry))
            .collect();
        if valid_maps.is_empty() {
            return Err(format!("no valid map-cache found in {map_dir}"));
        }
        valid_maps.sort_by(|a, b| a.name.cmp(&b.name));
        let known_maps: HashSet<String> = valid_maps.iter().map(|map| map.name.clone()).collect();
        let (warps, dropped_warps) = Self::drop_warps_to_unknown_maps(warps, &known_maps);
        if !dropped_warps.is_empty() {
            let unknown_destinations: BTreeSet<&str> = dropped_warps.iter().map(|(_, dest)| dest.as_str()).collect();
            warn!(
                "Disabled {} warps to maps without map-cache: {}",
                dropped_warps.len(),
                unknown_destinations.into_iter().collect::<Vec<_>>().join(", ")
            );
        }
        let mut maps = HashMap::<String, Map>::new();
        for dimensions in valid_maps {
            let map_name = dimensions.name;
            let mut map = Map::new(
                dimensions.x_size,
                dimensions.y_size,
                dimensions.cell_count as i32,
                map_name.clone(),
                Self::name_with_ext(map_name.as_str()),
                Default::default(),
                Default::default(),
                Default::default(),
            );
            map.set_warps(warps.get(&map_name).unwrap_or(&vec![]), map_items);
            map.set_mob_spawns(mob_spawns.get(&map_name).unwrap_or(&vec![]));
            map.set_scripts(scripts.get(&map_name).unwrap_or(&vec![]), map_items);
            maps.insert(map_name, map);
        }
        Ok(maps)
    }

    fn read_map_dimensions(map_dir: &Path, entry: std::io::Result<fs::DirEntry>) -> Option<MapDimensions> {
        let file_name = match entry {
            Ok(entry) => entry.file_name(),
            Err(e) => {
                warn!("Unreadable entry in map-cache directory skipped: {e}");
                return None;
            }
        };
        let Some(file_name) = file_name.to_str() else {
            warn!("Map-cache file {file_name:?} skipped: name is not valid UTF-8");
            return None;
        };
        let name = file_paths::map::name_from_cache_file(file_name);
        let cells = match map_cache::read_mcache(map_dir, name) {
            Ok(cells) => cells,
            Err(e) => {
                error!("Map-cache {name} skipped: {e}");
                return None;
            }
        };
        if !cells.cells.iter().any(|cell| cell & CellType::Walkable.as_flag() != 0) {
            error!("Map-cache {name} skipped: no walkable cell");
            return None;
        }
        Some(MapDimensions {
            name: name.to_string(),
            x_size: cells.xs,
            y_size: cells.ys,
            cell_count: cells.cells.len(),
        })
    }

    pub fn drop_warps_to_unknown_maps(warps: WarpsBySourceMap, known_maps: &HashSet<String>) -> (WarpsBySourceMap, Vec<(String, String)>) {
        let mut kept = WarpsBySourceMap::new();
        let mut dropped = vec![];
        for (source_map, source_warps) in warps {
            for warp in source_warps {
                if known_maps.contains(&Map::name_without_ext(&warp.dest_map_name)) {
                    kept.entry(source_map.clone()).or_default().push(warp);
                } else {
                    dropped.push((source_map.clone(), warp.dest_map_name));
                }
            }
        }
        (kept, dropped)
    }

    // This method is called each time a new instance is created. If we load this
    // during boot it comes with 2 drawback:
    // - It slow done startup (yet it can be improved)
    // - We may store in memory cells for map that are not visited by player
    pub fn generate_cells(name: &str, map_dir: &'static str) -> Result<Vec<u16>, map_cache::MapCacheError> {
        map_cache::read_mcache(Path::new(map_dir), name).map(|map| map.cells)
    }

    fn name_with_ext(map_name: &str) -> String {
        if !map_name.ends_with(MAP_EXT) {
            format!("{map_name}{MAP_EXT}")
        } else {
            map_name.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};
    use std::fs::{self, File};
    use std::path::Path;

    use super::MapLoader;
    use crate::server::boot::NpcLoaderTrait;
    use crate::server::boot::warps_loader::WarpLoader;
    use crate::server::model::warp::Warp;
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::tests::common::before_all;

    fn warp(source: &str, dest: &str) -> Warp {
        let mut warp = Warp::new();
        warp.set_map_name(source.to_string());
        warp.set_dest_map_name(dest.to_string());
        warp
    }

    fn warps_of(entries: &[(&str, &str)]) -> HashMap<String, Vec<Warp>> {
        let mut warps: HashMap<String, Vec<Warp>> = HashMap::new();
        for (source, dest) in entries {
            warps.entry(source.to_string()).or_default().push(warp(source, dest));
        }
        warps
    }

    fn known(names: &[&str]) -> HashSet<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    fn collect_txt_files(dir: &Path, files: &mut Vec<std::path::PathBuf>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect_txt_files(&path, files);
            } else if path.extension().is_some_and(|ext| ext == "txt") {
                files.push(path);
            }
        }
    }

    #[test]
    fn drop_warps_to_unknown_maps_should_keep_known_destinations() {
        let warps = warps_of(&[("prontera", "prt_fild08"), ("prt_fild08", "prontera")]);

        let (kept, dropped) = MapLoader::drop_warps_to_unknown_maps(warps, &known(&["prontera", "prt_fild08"]));

        assert_eq!(kept.get("prontera").map(Vec::len), Some(1));
        assert_eq!(kept.get("prt_fild08").map(Vec::len), Some(1));
        assert!(dropped.is_empty());
    }

    #[test]
    fn drop_warps_to_unknown_maps_should_drop_unknown_destinations() {
        let warps = warps_of(&[("new_1-1", "new_1-2"), ("new_1-1", "new_1-1")]);

        let (kept, dropped) = MapLoader::drop_warps_to_unknown_maps(warps, &known(&["new_1-1"]));

        let kept_dest: Vec<&str> = kept["new_1-1"].iter().map(|warp| warp.dest_map_name.as_str()).collect();
        assert_eq!(kept_dest, vec!["new_1-1"]);
        assert_eq!(dropped, vec![("new_1-1".to_string(), "new_1-2".to_string())]);
    }

    #[test]
    fn drop_warps_to_unknown_maps_should_match_dest_without_ext() {
        let warps = warps_of(&[("prt_fild08", "prontera.gat")]);

        let (kept, dropped) = MapLoader::drop_warps_to_unknown_maps(warps, &known(&["prontera", "prt_fild08"]));

        assert_eq!(kept.get("prt_fild08").map(Vec::len), Some(1));
        assert!(dropped.is_empty());
    }

    #[test]
    fn drop_warps_to_unknown_maps_should_leave_no_dangling_warp_in_config() {
        before_all();
        let config = GlobalConfigService::instance().config();
        let mut files = vec![];
        collect_txt_files(
            &Path::new("..").join(file_paths::script::NPC_DIR).join("pre-re/warps"),
            &mut files,
        );
        let mut warps: HashMap<String, Vec<Warp>> = HashMap::new();
        for path in files {
            for warp in WarpLoader::parse_npc(&File::open(path).unwrap(), config).unwrap() {
                warps.entry(warp.map_name.clone()).or_default().push(warp);
            }
        }
        let known_maps: HashSet<String> = fs::read_dir(Path::new("..").join(file_paths::map::CACHE_DIR))
            .unwrap()
            .map(|entry| file_paths::map::name_from_cache_file(entry.unwrap().file_name().to_str().unwrap()).to_string())
            .collect();

        let (kept, dropped) = MapLoader::drop_warps_to_unknown_maps(warps, &known_maps);

        assert!(dropped.iter().any(|(source, dest)| source == "new_1-1" && dest == "new_1-2"));
        for warp in kept.values().flatten() {
            let dest = crate::server::model::map::Map::name_without_ext(&warp.dest_map_name);
            assert!(known_maps.contains(&dest), "warp {} -> {} still dangling", warp.map_name, dest);
        }
    }
}
