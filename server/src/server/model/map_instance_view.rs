use hashbrown::HashMap;
use models::item::DroppedItem;
use models::status::StatusSnapshot;
use movement::position::Position;

use crate::server::model::map_item::{MapItem, MapItemSnapshot, MapItemType, ToMapItem, ToMapItemSnapshot};
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::status_effect_notification::{active_efsts, opt1_of, opt2_of};
use crate::server::service::status_effect_service::apply_stat_down;
use crate::server::state::map_instance::MapInstanceState;
use crate::server::state::mob::{Mob, MobAction};
use crate::util::hasher::NoopHasherU32;

/// Immutable copy of a map instance, published by its loop thread for every
/// other thread.
#[derive(Default)]
pub struct MapInstanceView {
    map_items: HashMap<u32, MapItem, NoopHasherU32>,
    mobs: HashMap<u32, MobView, NoopHasherU32>,
    dropped_items: HashMap<u32, DroppedItem, NoopHasherU32>,
    mob_movement_paused: bool,
}

/// The part of a `Mob` other threads need.
#[derive(Clone)]
pub struct MobView {
    pub id: u32,
    pub mob_id: i16,
    pub name_english: String,
    pub x: u16,
    pub y: u16,
    pub status: StatusSnapshot,
    pub action: MobAction,
    /// `movements.first()`, the position move packets are built with. `None`
    /// when the mob has no path, so it also answers `Mob::is_moving`.
    pub next_step: Option<Position>,
    pub body_state: i16,
    pub health_state: i16,
    pub efsts: Vec<(i16, u128, [i32; 3])>,
}

impl From<&Mob> for MobView {
    fn from(mob: &Mob) -> Self {
        let cfg = &GlobalConfigService::instance().config().game.status_effect_wuxia;
        let mut status = mob.status.clone();
        apply_stat_down(cfg, &mut status, &mob.status_effects);
        Self {
            id: mob.id,
            mob_id: mob.mob_id,
            name_english: mob.name_english.clone(),
            x: mob.x,
            y: mob.y,
            status,
            action: mob.action.clone(),
            next_step: mob.movements.first().map(|movement| *movement.position()),
            body_state: opt1_of(&mob.status_effects),
            health_state: opt2_of(&mob.status_effects),
            efsts: active_efsts(cfg, &mob.status_effects),
        }
    }
}

impl MobView {
    pub fn position(&self) -> Position {
        Position {
            x: self.x,
            y: self.y,
            dir: 0,
        }
    }

    pub fn is_moving(&self) -> bool {
        self.next_step.is_some()
    }

    pub fn is_idle(&self) -> bool {
        matches!(self.action, MobAction::Idle)
    }

    pub fn is_chasing(&self) -> bool {
        matches!(self.action, MobAction::Chasing { .. })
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
                dir: 3, // same as Mob
            },
        }
    }
}

impl MapInstanceView {
    pub fn from_state(state: &MapInstanceState) -> Self {
        Self {
            map_items: state.map_items().clone(),
            mobs: state.mobs().iter().map(|(id, mob)| (*id, MobView::from(mob))).collect(),
            dropped_items: state.dropped_items().clone(),
            mob_movement_paused: state.mob_movement_paused(),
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

    /// Position of a mob or a dropped item, the map items that only live in the
    /// instance state.
    pub fn position_of(&self, map_item: &MapItem) -> Option<Position> {
        match map_item.object_type() {
            MapItemType::Mob => self.get_mob(map_item.id()).map(|mob| Position {
                x: mob.x,
                y: mob.y,
                dir: 3, // TODO add dir to mob
            }),
            MapItemType::DroppedItem => self.get_dropped_item(map_item.id()).map(|dropped_item| Position {
                x: dropped_item.x(),
                y: dropped_item.y(),
                dir: 0,
            }),
            _ => None,
        }
    }

    pub fn mob_movement_paused(&self) -> bool {
        self.mob_movement_paused
    }
}
