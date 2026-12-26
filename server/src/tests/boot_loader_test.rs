use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use configuration::configuration::Config;
use flate2::Compression;
use flate2::write::ZlibEncoder;
use map_cache::MapCacheError;
use models::enums::EnumWithMaskValueU16;
use models::enums::cell::CellType;
use tokio::runtime::Runtime;

use crate::repository::model::mob_model::{MobModel, MobModels};
use crate::server::boot::map_loader::MapLoader;
use crate::server::boot::mob_spawn_loader::{MobSpawnLoader, parse_spawn_line};
use crate::server::boot::warps_loader::{WarpLoader, parse_warp_line};
use crate::server::boot::{NpcLoader, NpcLoaderTrait};
use crate::server::model::Npc;
use crate::server::model::map::Map;
use crate::server::model::map_item::MapItems;
use crate::server::model::mob_spawn::MobSpawn;
use crate::server::model::warp::Warp;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::tests::common;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "ro-boot-{}-{tag}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn leak(&self) -> &'static str {
        Box::leak(self.0.to_string_lossy().into_owned().into_boxed_str())
    }

    fn write(&self, name: &str, content: &str) -> &Self {
        fs::write(self.0.join(name), content).unwrap();
        self
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write_mcache(dir: &TempDir, name: &str, x_size: i16, y_size: i16, raw_cells: &[u8]) {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(raw_cells).unwrap();
    let compressed = encoder.finish().unwrap();
    let mut bytes = vec![0u8, 0];
    bytes.extend_from_slice(&md5::compute(&compressed).0);
    bytes.extend_from_slice(&x_size.to_le_bytes());
    bytes.extend_from_slice(&y_size.to_le_bytes());
    bytes.extend_from_slice(&(raw_cells.len() as i32).to_le_bytes());
    bytes.extend_from_slice(&compressed);
    fs::write(file_paths::map::cache_file(dir.path(), name), bytes).unwrap();
}

fn write_corrupt_mcache(dir: &TempDir, name: &str) {
    write_mcache(dir, name, 4, 4, &[0; 16]);
    let path = file_paths::map::cache_file(dir.path(), name);
    let mut bytes = fs::read(&path).unwrap();
    *bytes.last_mut().unwrap() ^= 0xFF;
    fs::write(path, bytes).unwrap();
}

fn within_two_seconds<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(work());
    });
    receiver.recv_timeout(Duration::from_secs(2)).ok()
}

fn config() -> &'static Config {
    common::before_all();
    GlobalConfigService::instance().config()
}

fn mobs_by_id() -> HashMap<u32, MobModel> {
    common::before_all();
    let models: MobModels = serde_json::from_str(&fs::read_to_string(file_paths::at_str("..", file_paths::config::MOBS)).unwrap()).unwrap();
    let mobs: Vec<MobModel> = models.into();
    mobs.into_iter().map(|mob| (mob.id as u32, mob)).collect()
}

fn warp_to(source: &str, dest: &str) -> Warp {
    let mut warp = Warp::new();
    warp.set_map_name(source.to_string());
    warp.set_dest_map_name(dest.to_string());
    warp
}

const POR: &str = "\tmonster\tPoring\t1002,5";

fn monsters_root(files: &[(&str, &str)]) -> TempDir {
    let root = TempDir::new("monsters");
    let conf: String = files.iter().map(|(name, _)| format!("npc: {name}\n")).collect();
    root.write(file_paths::script::MONSTERS_CONF, &conf);
    for (name, content) in files {
        root.write(name, content);
    }
    root
}

fn load_spawns(root: &TempDir) -> HashMap<String, Vec<MobSpawn>> {
    let runtime = Arc::new(Runtime::new().unwrap());
    MobSpawnLoader::load_mob_spawns(config(), mobs_by_id(), root.leak(), runtime)
        .join()
        .expect("mob spawn loading must not panic")
}

#[test]
fn find_random_walkable_cell_returns_none_without_walkable_cell() {
    let cells = vec![0u16; 100];

    let found = within_two_seconds(move || Map::find_random_walkable_cell(&cells, 10));

    assert_eq!(found, Some(None));
}

#[test]
fn find_random_walkable_cell_returns_none_on_empty_cells() {
    let found = within_two_seconds(|| Map::find_random_walkable_cell(&[], 10));

    assert_eq!(found, Some(None));
}

#[test]
fn find_random_walkable_cell_returns_the_only_walkable_cell() {
    let mut cells = vec![0u16; 100];
    cells[3 + 7 * 10] = CellType::Walkable.as_flag() | CellType::Shootable.as_flag();

    let found = within_two_seconds(move || Map::find_random_walkable_cell(&cells, 10));

    assert_eq!(found, Some(Some((3, 7))));
}

#[test]
fn load_maps_skips_corrupt_and_unwalkable_map_cache() {
    let dir = TempDir::new("maps");
    write_mcache(&dir, "good_map", 4, 4, &[0; 16]);
    write_corrupt_mcache(&dir, "corrupt_map");
    write_mcache(&dir, "wall_map", 4, 4, &[1; 16]);
    let warps = HashMap::from([(
        "good_map".to_string(),
        vec![
            warp_to("good_map", "good_map"),
            warp_to("good_map", "corrupt_map"),
            warp_to("good_map", "wall_map"),
        ],
    )]);

    let maps = MapLoader::load_maps(
        warps,
        Default::default(),
        Default::default(),
        &mut MapItems::default(),
        dir.leak(),
    )
    .unwrap();

    assert_eq!(maps.keys().collect::<Vec<_>>(), vec!["good_map"]);
    assert_eq!(maps["good_map"].warps().len(), 1);
    assert_eq!(maps["good_map"].length(), 16);
}

#[test]
fn load_maps_errors_when_no_map_is_valid() {
    let dir = TempDir::new("no-valid-maps");
    write_corrupt_mcache(&dir, "corrupt_map");

    let loaded = MapLoader::load_maps(
        Default::default(),
        Default::default(),
        Default::default(),
        &mut MapItems::default(),
        dir.leak(),
    );

    assert!(loaded.is_err());
}

#[test]
fn load_maps_keeps_all_shipped_maps() {
    let map_dir: &'static str = Box::leak(file_paths::at_str("..", file_paths::map::CACHE_DIR).into_boxed_str());
    let shipped = fs::read_dir(map_dir)
        .unwrap()
        .filter(|entry| {
            entry
                .as_ref()
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(file_paths::map::CACHE_EXT)
        })
        .count();

    let maps = MapLoader::load_maps(
        Default::default(),
        Default::default(),
        Default::default(),
        &mut MapItems::default(),
        map_dir,
    )
    .unwrap();

    assert!(shipped > 800);
    assert_eq!(maps.len(), shipped);
}

#[test]
fn generate_cells_returns_error_on_corrupt_file() {
    let dir = TempDir::new("cells");
    write_corrupt_mcache(&dir, "corrupt_map");

    let result = MapLoader::generate_cells("corrupt_map", dir.leak());

    assert!(matches!(result, Err(MapCacheError::ChecksumMismatch(_))));
}

#[test]
fn parse_warp_line_cases() {
    let valid = parse_warp_line("anthell01,253,32,0\twarp\tant01\t2,1,anthell02,34,263")
        .unwrap()
        .unwrap();
    assert_eq!(valid.name, "ant01");
    assert_eq!(valid.map_name, "anthell01");
    assert_eq!((valid.x, valid.y, valid.x_size, valid.y_size), (253, 32, 2, 1));
    assert_eq!(valid.dest_map_name, "anthell02");
    assert_eq!((valid.to_x, valid.to_y), (34, 263));

    for bad in [
        "anthell01,253,32,0\twarp\tant01",
        "anthell01,253,32,0\twarp\tant01\t2,1,anthell02,34",
        "anthell01,abc,32,0\twarp\tant01\t2,1,anthell02,34,263",
        "anthell01,-5,32,0\twarp\tant01\t2,1,anthell02,34,263",
        "anthell01,253\twarp\tant01\t2,1,anthell02,34,263",
    ] {
        assert!(parse_warp_line(bad).is_err(), "{bad:?} must be rejected");
    }

    assert!(
        parse_warp_line("// anthell01,253,32,0\twarp\tant01\t2,1,anthell02,34,263")
            .unwrap()
            .is_none()
    );
    assert!(parse_warp_line("anthell01,253,32,0\tscript\tant01\t-1,{").unwrap().is_none());
}

#[test]
fn warp_file_keeps_good_lines() {
    let dir = TempDir::new("warps");
    dir.write(
        "warps.txt",
        "a_map,1,1,0\twarp\tgood1\t1,1,b_map,2,2\na_map,x,1,0\twarp\tbad\t1,1,b_map,2,2\nb_map,3,3,0\twarp\tgood2\t1,1,a_map,4,4\n",
    );

    let warps = WarpLoader::parse_npc(&File::open(dir.path().join("warps.txt")).unwrap(), config()).unwrap();

    assert_eq!(
        warps.iter().map(|warp| warp.name.as_str()).collect::<Vec<_>>(),
        vec!["good1", "good2"]
    );
}

#[test]
fn parse_spawn_line_rejects_bad_fields() {
    let config = config();
    for bad in [
        "prt_fild08,x,0\tmonster\tPoring\t1002,5",
        "prt_fild08,-1,0\tmonster\tPoring\t1002,5",
        "prt_fild08,0,0,a,b\tmonster\tPoring\t1002,5",
        "prt_fild08,0,0\tmonster\tPoring,zz\t1002,5",
        "prt_fild08,0,0\tmonster\tPoring\t1002",
        "prt_fild08,0,0\tmonster\tPoring\t1002,abc",
        "prt_fild08,0,0\tmonster\tPoring\t",
    ] {
        let parsed = std::panic::catch_unwind(|| parse_spawn_line(bad, 0, config));
        assert!(matches!(parsed, Ok(Err(_))), "{bad:?} must return Err without panicking");
    }
}

#[test]
fn mob_spawn_file_keeps_good_lines() {
    let dir = TempDir::new("spawn-file");
    dir.write(
        "spawns.txt",
        &format!("prt_fild08,0,0{POR}\nprt_fild08,x,0{POR}\nprt_fild09,0,0{POR}\n"),
    );

    let spawns = MobSpawnLoader::parse_npc(&File::open(dir.path().join("spawns.txt")).unwrap(), config()).unwrap();

    assert_eq!(
        spawns.iter().map(|spawn| spawn.map_name.as_str()).collect::<Vec<_>>(),
        vec!["prt_fild08", "prt_fild09"]
    );
}

#[test]
fn load_mob_spawns_drops_unknown_mob_id() {
    let root = monsters_root(&[(
        "spawns.txt",
        &format!("prt_fild08,0,0{POR}\nprt_fild08,0,0\tmonster\tGhost\t32000,5\nprt_fild09,0,0{POR}\n"),
    )]);

    let spawns = load_spawns(&root);

    let loaded: Vec<&MobSpawn> = spawns.values().flatten().collect();
    assert_eq!(loaded.len(), 2);
    assert!(loaded.iter().all(|spawn| spawn.mob_id == 1002));
}

#[test]
fn mob_spawn_ids_are_unique_per_map() {
    let root = monsters_root(&[
        ("first.txt", &format!("prt_fild08,0,0{POR}\nprt_fild08,1,1{POR}\n")),
        ("second.txt", &format!("prt_fild08,2,2{POR}\n")),
    ]);

    let spawns = load_spawns(&root);

    let ids: Vec<u32> = spawns["prt_fild08"].iter().map(|spawn| spawn.id).collect();
    assert_eq!(ids.len(), 3);
    assert_eq!(ids.iter().collect::<HashSet<_>>().len(), 3, "ids: {ids:?}");
}

static RUNNING_PARSES: AtomicUsize = AtomicUsize::new(0);
static MAX_RUNNING_PARSES: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone)]
struct SlowNpc;

impl Npc for SlowNpc {
    fn get_map_name(&self) -> String {
        "slow_map".to_string()
    }
}

struct SlowParser;

impl NpcLoaderTrait<SlowNpc> for SlowParser {
    fn parse_npc(_file: &File, _config: &'static Config) -> Result<Vec<SlowNpc>, String> {
        let running = RUNNING_PARSES.fetch_add(1, Ordering::SeqCst) + 1;
        MAX_RUNNING_PARSES.fetch_max(running, Ordering::SeqCst);
        thread::sleep(Duration::from_millis(20));
        RUNNING_PARSES.fetch_sub(1, Ordering::SeqCst);
        Ok(vec![SlowNpc])
    }
}

#[test]
fn npc_loader_respects_parallel_execution() {
    let root = TempDir::new("npc-parallel");
    let names: Vec<String> = (0..5).map(|i| format!("file{i}.txt")).collect();
    for name in &names {
        root.write(name, "");
    }
    root.write(
        "conf.txt",
        &names.iter().map(|name| format!("npc: {name}\n")).collect::<String>(),
    );
    let loader = NpcLoader {
        conf_file: File::open(root.path().join("conf.txt")).unwrap(),
        root_path: root.path().to_string_lossy().into_owned(),
        parallel_execution: 1,
    };

    let loaded = Runtime::new().unwrap().block_on(loader.load_npc::<SlowNpc, SlowParser>(config()));

    assert_eq!(loaded["slow_map"].len(), 5);
    assert_eq!(MAX_RUNNING_PARSES.load(Ordering::SeqCst), 1);
}
