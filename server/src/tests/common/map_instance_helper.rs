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
use crate::server::model::tasks_queue::TasksQueue;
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
        Arc::new(Vm::new(&file_paths::at_str("..", file_paths::script::NATIVE_FUNCTIONS), DebugFlag::None.value())),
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
        Arc::new(Vm::new(&file_paths::at_str("..", file_paths::script::NATIVE_FUNCTIONS), DebugFlag::None.value())),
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
    let map: &'static Map = Box::leak(Box::new(Map::new(
        x_size,
        y_size,
        x_size as i32 * y_size as i32,
        name.to_string(),
        format!("{name}.gat"),
        Default::default(),
        Default::default(),
        Default::default(),
    )));
    MapInstance::from_map(
        Arc::new(Vm::new(&file_paths::at_str("..", file_paths::script::NATIVE_FUNCTIONS), DebugFlag::None.value())),
        map,
        0,
        cells,
        client_notification_channel,
        MapItems::new(0),
        task_queue,
    )
}
