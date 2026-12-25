use std::sync::mpsc::SyncSender;
use std::sync::{Arc, OnceLock};

use models::enums::EnumWithMaskValueU16;
use models::enums::cell::CellType;
use rathena_script_lang_interpreter::lang::vm::{DebugFlag, Vm};

use crate::server::model::events::client_notification::Notification;
use crate::server::model::events::map_event::MapEvent;
use crate::server::model::map::Map;
use crate::server::model::map_instance::{MapInstance, MapInstanceKey};
use crate::server::model::map_item::MapItems;
use crate::server::model::mob_spawn::{MobSpawn, MobType};
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::state::map_instance::MapInstanceState;

static EMPTY_MAP: OnceLock<Map> = OnceLock::new();
pub fn create_empty_map_instance_state() -> MapInstanceState {
    let cells: Vec<u16> = vec![CellType::Walkable.as_flag(); 100 * 100 + 1];
    MapInstanceState::new(
        MapInstanceKey::new("empty.gat".to_string(), 0),
        100,
        100,
        Arc::new(cells),
        MapItems::new(0),
        Default::default(),
    )
}

pub fn create_empty_map() -> &'static Map {
    EMPTY_MAP.get_or_init(|| {
        Map::new(
            100,
            100,
            100 * 100,
            "empty".to_string(),
            "empty.gat".to_string(),
            Default::default(),
            Default::default(),
            Default::default(),
        )
    })
}
pub fn create_empty_map_instance(
    client_notification_channel: SyncSender<Notification>,
    task_queue: Arc<TasksQueue<MapEvent>>,
) -> MapInstance {
    let cells: Vec<u16> = vec![CellType::Walkable.as_flag(); 100 * 100 + 1];
    MapInstance::from_map(
        Arc::new(Vm::new(
            &file_paths::at_str("..", file_paths::script::NATIVE_FUNCTIONS),
            DebugFlag::None.value(),
        )),
        create_empty_map(),
        0,
        cells,
        client_notification_channel,
        MapItems::new(0),
        task_queue,
    )
}

pub fn create_named_map_instance(
    name: &str,
    client_notification_channel: SyncSender<Notification>,
    task_queue: Arc<TasksQueue<MapEvent>>,
) -> MapInstance {
    let map: &'static Map = Box::leak(Box::new(Map::new(
        100,
        100,
        100 * 100,
        name.to_string(),
        format!("{name}.gat"),
        Default::default(),
        Default::default(),
        Default::default(),
    )));
    let cells: Vec<u16> = vec![CellType::Walkable.as_flag(); 100 * 100 + 1];
    MapInstance::from_map(
        Arc::new(Vm::new(
            &file_paths::at_str("..", file_paths::script::NATIVE_FUNCTIONS),
            DebugFlag::None.value(),
        )),
        map,
        0,
        cells,
        client_notification_channel,
        MapItems::new(0),
        task_queue,
    )
}

pub fn create_named_map_instance_with_cells(
    name: &str,
    x_size: u16,
    y_size: u16,
    cells: Vec<u16>,
    client_notification_channel: SyncSender<Notification>,
    task_queue: Arc<TasksQueue<MapEvent>>,
) -> MapInstance {
    create_named_map_instance_with_warps(
        name,
        x_size,
        y_size,
        cells,
        Default::default(),
        client_notification_channel,
        task_queue,
    )
}

pub fn create_named_map_instance_with_warps(
    name: &str,
    x_size: u16,
    y_size: u16,
    cells: Vec<u16>,
    warps: Vec<crate::server::model::warp::Warp>,
    client_notification_channel: SyncSender<Notification>,
    task_queue: Arc<TasksQueue<MapEvent>>,
) -> MapInstance {
    let map: &'static Map = Box::leak(Box::new(Map::new(
        x_size,
        y_size,
        x_size as i32 * y_size as i32,
        name.to_string(),
        format!("{name}.gat"),
        warps,
        Default::default(),
        Default::default(),
    )));
    MapInstance::from_map(
        Arc::new(Vm::new(
            &file_paths::at_str("..", file_paths::script::NATIVE_FUNCTIONS),
            DebugFlag::None.value(),
        )),
        map,
        0,
        cells,
        client_notification_channel,
        MapItems::new(0),
        task_queue,
    )
}

pub fn create_spawning_map_instance(
    name: &str,
    spawn_amount: i16,
    first_item_id: u32,
    client_notification_channel: SyncSender<Notification>,
) -> Arc<MapInstance> {
    let info = GlobalConfigService::instance().get_mob_by_name("PORING").clone();
    let spawn = MobSpawn {
        map_name: name.to_string(),
        name: info.name.clone(),
        mob_id: info.id as i16,
        to_spawn_amount: spawn_amount,
        id: 1,
        x: 90,
        y: 90,
        x_size: 0,
        y_size: 0,
        mob_type: MobType::Monster,
        fixed_delay_in_ms: 0,
        random_variance_delay_in_ms: 0,
        level: 1,
        info,
    };
    let map: &'static Map = Box::leak(Box::new(Map::new(
        100,
        100,
        100 * 100,
        name.to_string(),
        format!("{name}.gat"),
        Default::default(),
        vec![spawn],
        Default::default(),
    )));
    Arc::new(MapInstance::from_map(
        Arc::new(Vm::new(
            &file_paths::at_str("..", file_paths::script::NATIVE_FUNCTIONS),
            DebugFlag::None.value(),
        )),
        map,
        0,
        vec![CellType::Walkable.as_flag(); 100 * 100 + 1],
        client_notification_channel,
        MapItems::new(first_item_id),
        Arc::new(TasksQueue::new()),
    ))
}

pub fn create_named_map_instance_with_items(
    name: &str,
    map_items: MapItems,
    client_notification_channel: SyncSender<Notification>,
    task_queue: Arc<TasksQueue<MapEvent>>,
) -> MapInstance {
    let map: &'static Map = Box::leak(Box::new(Map::new(
        100,
        100,
        100 * 100,
        name.to_string(),
        format!("{name}.gat"),
        Default::default(),
        Default::default(),
        Default::default(),
    )));
    MapInstance::from_map(
        Arc::new(Vm::new(
            &file_paths::at_str("..", file_paths::script::NATIVE_FUNCTIONS),
            DebugFlag::None.value(),
        )),
        map,
        0,
        vec![CellType::Walkable.as_flag(); 100 * 100 + 1],
        client_notification_channel,
        map_items,
        task_queue,
    )
}
