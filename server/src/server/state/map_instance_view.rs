use std::collections::HashMap;

use models::item::DroppedItem;
use models::status::StatusSnapshot;
use movement::Movement;
use movement::position::Position;

use crate::server::model::map_item::{MapItem, MapItemSnapshot, MapItemType, ToMapItem, ToMapItemSnapshot};
use crate::server::state::mob::Mob;
use crate::util::hasher::NoopHasherU32;

#[derive(Clone, Debug)]
pub struct MobView {
    pub id: u32,
    pub mob_id: i16,
    pub name_english: String,
    pub x: u16,
    pub y: u16,
    pub status: StatusSnapshot,
    pub movements: Vec<Movement>,
}

impl MobView {
    pub fn x(&self) -> u16 {
        self.x
    }

    pub fn y(&self) -> u16 {
        self.y
    }

    pub fn position(&self) -> Position {
        Position {
            x: self.x,
            y: self.y,
            dir: 0,
        }
    }

    pub fn is_moving(&self) -> bool {
        !self.movements.is_empty()
    }
}

impl From<&Mob> for MobView {
    fn from(mob: &Mob) -> Self {
        Self {
            id: mob.id,
            mob_id: mob.mob_id,
            name_english: mob.name_english.clone(),
            x: mob.x,
            y: mob.y,
            status: mob.status.clone(),
            movements: mob.movements.clone(),
        }
    }
}

impl ToMapItem for MobView {
    fn to_map_item(&self) -> MapItem {
        MapItem::new(self.id, self.mob_id, MapItemType::Mob)
    }
}

impl ToMapItemSnapshot for MobView {
    fn to_map_item_snapshot(&self) -> MapItemSnapshot {
        MapItemSnapshot {
            map_item: self.to_map_item(),
            position: Position {
                x: self.x,
                y: self.y,
                dir: 3,
            },
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct MapInstanceView {
    pub(crate) map_items: hashbrown::HashMap<u32, MapItem, NoopHasherU32>,
    pub(crate) mobs: HashMap<u32, MobView, NoopHasherU32>,
    pub(crate) dropped_items: hashbrown::HashMap<u32, DroppedItem, NoopHasherU32>,
}

impl MapInstanceView {
    pub fn map_items(&self) -> &hashbrown::HashMap<u32, MapItem, NoopHasherU32> {
        &self.map_items
    }

    pub fn get_mob(&self, mob_id: u32) -> Option<&MobView> {
        self.mobs.get(&mob_id)
    }

    pub fn get_dropped_item(&self, dropped_item_id: u32) -> Option<&DroppedItem> {
        self.dropped_items.get(&dropped_item_id)
    }
}
