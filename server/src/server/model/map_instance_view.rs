use hashbrown::HashMap;
use models::item::DroppedItem;
use models::status::StatusSnapshot;
use movement::position::Position;

use crate::server::model::map_item::{MapItem, MapItemSnapshot, ToMapItem, ToMapItemSnapshot};
use crate::server::state::map_instance::MapInstanceState;
use crate::server::state::mob::MobAction;
use crate::util::hasher::NoopHasherU32;

/// Immutable copy of a map instance, published by its loop thread for every other
/// thread.
#[derive(Default)]
pub struct MapInstanceView {
    map_items: HashMap<u32, MapItem, NoopHasherU32>,
    mobs: HashMap<u32, MobView, NoopHasherU32>,
    dropped_items: HashMap<u32, DroppedItem, NoopHasherU32>,
    mob_movement_paused: bool,
}

#[derive(Clone)]
pub struct MobView {
    pub id: u32,
    pub mob_id: i16,
    pub name_english: String,
    pub x: u16,
    pub y: u16,
    pub status: StatusSnapshot,
    pub action: MobAction,
    pub next_step: Option<Position>,
}

impl MobView {
    pub fn position(&self) -> Position {
        todo!()
    }

    pub fn is_moving(&self) -> bool {
        todo!()
    }

    pub fn is_idle(&self) -> bool {
        todo!()
    }

    pub fn is_chasing(&self) -> bool {
        todo!()
    }
}

impl ToMapItem for MobView {
    fn to_map_item(&self) -> MapItem {
        todo!()
    }
}

impl ToMapItemSnapshot for MobView {
    fn to_map_item_snapshot(&self) -> MapItemSnapshot {
        todo!()
    }
}

impl MapInstanceView {
    pub fn from_state(state: &MapInstanceState) -> Self {
        Self {
            map_items: state.map_items().clone(),
            dropped_items: state.dropped_items().clone(),
            mob_movement_paused: state.mob_movement_paused(),
            ..Default::default()
        }
    }

    pub fn map_items(&self) -> &HashMap<u32, MapItem, NoopHasherU32> {
        &self.map_items
    }

    pub fn get_map_item(&self, id: u32) -> Option<&MapItem> {
        self.map_items.get(&id)
    }

    pub fn mobs(&self) -> &HashMap<u32, MobView, NoopHasherU32> {
        &self.mobs
    }

    pub fn get_mob(&self, id: u32) -> Option<&MobView> {
        self.mobs.get(&id)
    }

    pub fn dropped_items(&self) -> &HashMap<u32, DroppedItem, NoopHasherU32> {
        &self.dropped_items
    }

    pub fn get_dropped_item(&self, id: u32) -> Option<&DroppedItem> {
        self.dropped_items.get(&id)
    }

    pub fn mob_movement_paused(&self) -> bool {
        self.mob_movement_paused
    }
}
