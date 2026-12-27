use std::collections::HashMap;
use std::sync::Arc;

use models::enums::EnumWithMaskValueU16;
use models::enums::cell::CellType;
use models::item::DroppedItem;

use crate::server::model::map_instance::MapInstanceKey;
use crate::server::model::map_item::{MapItem, MapItemSnapshot, MapItemType, MapItems, ToMapItem};
use crate::server::model::mob_spawn::MobSpawn;
use crate::server::state::map_instance_view::{MapInstanceView, MobView};
use crate::server::state::mob::Mob;
use crate::util::coordinate;
use crate::util::hasher::NoopHasherU32;

#[derive(SettersAll)]
pub struct MapInstanceState {
    key: MapInstanceKey,
    x_size: u16,
    y_size: u16,
    // index in this array will give x and y position of the cell.
    cells: Arc<Vec<u16>>,
    mobs: HashMap<u32, Mob, NoopHasherU32>,
    map_items: MapItems,
    dropped_items: hashbrown::HashMap<u32, DroppedItem, NoopHasherU32>,
    mob_spawns_tracks: HashMap<u32, MobSpawnTrack>,
    /// Character snapshots for mob AI targeting (updated via UpdateMobsFov)
    characters: Vec<MapItemSnapshot>,

    mob_movement_paused: bool,
    removed_item_notifications: Vec<u32>,
}

pub fn is_warp_cell_in(cells: &[u16], x_size: u16, x: u16, y: u16) -> bool {
    if cells.is_empty() {
        warn!("Cannot call is_warp_cell as cells are not initialized, returning false");
        return false;
    }
    let i = coordinate::get_cell_index_of(x, y, x_size);
    match cells.get(i) {
        Some(value) => (value & CellType::Warp.as_flag()) == CellType::Warp.as_flag(),
        None => false,
    }
}

pub struct MobSpawnTrack {
    pub spawn_id: u32,
    pub spawned_amount: i16,
    pub mob_respawn_at: Vec<u128>,
    pub fixed_delay_in_ms: u32,
    pub random_variance_delay_in_ms: u32,
}

impl MobSpawnTrack {
    pub fn default(spawn_id: u32) -> MobSpawnTrack {
        MobSpawnTrack {
            spawn_id,
            spawned_amount: 0,
            mob_respawn_at: Default::default(),
            fixed_delay_in_ms: 0,
            random_variance_delay_in_ms: 0,
        }
    }

    pub fn from_spawn(spawn: &MobSpawn) -> MobSpawnTrack {
        MobSpawnTrack {
            fixed_delay_in_ms: spawn.fixed_delay_in_ms,
            random_variance_delay_in_ms: spawn.random_variance_delay_in_ms,
            ..Self::default(spawn.id)
        }
    }

    pub fn increment_spawn(&mut self) {
        self.spawned_amount += 1;
    }

    pub fn decrement_spawn(&mut self) {
        self.spawned_amount -= 1;
    }
}

impl MapInstanceState {
    pub fn new(
        key: MapInstanceKey,
        x_size: u16,
        y_size: u16,
        cells: Arc<Vec<u16>>,
        map_items: MapItems,
        mob_spawns_tracks: HashMap<u32, MobSpawnTrack>,
    ) -> MapInstanceState {
        Self {
            key,
            x_size,
            y_size,
            cells,
            mobs: Default::default(),
            map_items,
            dropped_items: Default::default(),
            mob_spawns_tracks,
            characters: Vec::new(),
            mob_movement_paused: false,
            removed_item_notifications: Vec::new(),
        }
    }

    #[inline]
    pub fn get_cell_index_of(&self, x: u16, y: u16) -> usize {
        coordinate::get_cell_index_of(x, y, self.x_size())
    }

    pub fn is_warp_cell(&self, x: u16, y: u16) -> bool {
        is_warp_cell_in(self.cells(), self.x_size, x, y)
    }

    pub fn insert_item(&mut self, map_item: MapItem) {
        self.map_items.insert(map_item.id(), map_item);
    }

    pub fn remove_item(&mut self, map_item: MapItem) {
        self.remove_item_with_id(map_item.id());
    }

    pub fn remove_item_with_id(&mut self, id: u32) {
        self.map_items.remove(id);
    }

    pub fn get_mob(&self, mob_id: u32) -> Option<&Mob> {
        self.mobs().get(&mob_id)
    }

    pub fn mobs(&self) -> &HashMap<u32, Mob, NoopHasherU32> {
        &self.mobs
    }

    pub fn mobs_mut(&mut self) -> &mut HashMap<u32, Mob, NoopHasherU32> {
        &mut self.mobs
    }

    pub fn insert_mob(&mut self, mob: Mob) {
        self.insert_item(mob.to_map_item());
        self.mobs_mut().insert(mob.id, mob);
    }

    pub fn remove_mob(&mut self, id: u32) -> Option<Mob> {
        if let Some(mob) = self.mobs_mut().remove(&id) {
            self.remove_item(mob.to_map_item());
            Some(mob)
        } else {
            None
        }
    }

    pub fn get_dropped_item(&self, dropped_item_id: u32) -> Option<&DroppedItem> {
        self.dropped_items().get(&dropped_item_id)
    }

    fn dropped_items(&self) -> &hashbrown::HashMap<u32, DroppedItem, NoopHasherU32> {
        &self.dropped_items
    }

    fn dropped_items_mut(&mut self) -> &mut hashbrown::HashMap<u32, DroppedItem, NoopHasherU32> {
        &mut self.dropped_items
    }

    pub fn insert_dropped_item(&mut self, dropped_item: DroppedItem) {
        self.insert_item(dropped_item.to_map_item());
        self.dropped_items_mut()
            .insert_unique_unchecked(dropped_item.map_item_id, dropped_item);
    }

    pub fn push_removed_item_notification(&mut self, dropped_item_id: u32) {
        self.removed_item_notifications.push(dropped_item_id);
    }

    pub fn take_removed_item_notifications(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.removed_item_notifications)
    }

    pub fn remove_dropped_item(&mut self, id: u32) -> Option<DroppedItem> {
        if let Some(dropped_item) = self.dropped_items_mut().remove(&id) {
            self.remove_item(dropped_item.to_map_item());
            Some(dropped_item)
        } else {
            None
        }
    }

    pub fn map_items(&self) -> &hashbrown::HashMap<u32, MapItem, NoopHasherU32> {
        self.map_items.get()
    }

    pub fn map_items_mut(&mut self) -> &mut MapItems {
        &mut self.map_items
    }

    pub fn get_map_item(&self, item_id: u32) -> Option<&MapItem> {
        self.map_items().get(&item_id)
    }

    pub fn mob_spawns_tracks(&self) -> &HashMap<u32, MobSpawnTrack> {
        &self.mob_spawns_tracks
    }

    pub fn mob_spawns_tracks_mut(&mut self) -> &mut HashMap<u32, MobSpawnTrack> {
        &mut self.mob_spawns_tracks
    }

    pub fn to_view(&self) -> MapInstanceView {
        let mut mobs: HashMap<u32, MobView, NoopHasherU32> = HashMap::with_capacity_and_hasher(self.mobs.len(), Default::default());
        mobs.extend(
            self.mobs
                .values()
                .filter(|mob| mob.is_present())
                .map(|mob| (mob.id, MobView::from(mob))),
        );
        let mut map_items = hashbrown::HashMap::with_capacity_and_hasher(self.map_items().len(), Default::default());
        map_items.extend(
            self.map_items()
                .iter()
                .filter(|(id, item)| !matches!(item.object_type(), MapItemType::Mob) || mobs.contains_key(id))
                .map(|(id, item)| (*id, *item)),
        );
        MapInstanceView {
            map_items,
            mobs,
            dropped_items: self.dropped_items.clone(),
        }
    }

    pub fn key(&self) -> &MapInstanceKey {
        &self.key
    }

    pub fn cells(&self) -> &Vec<u16> {
        &self.cells
    }

    pub fn x_size(&self) -> u16 {
        self.x_size
    }

    pub fn y_size(&self) -> u16 {
        self.y_size
    }

    pub fn mob_movement_paused(&self) -> bool {
        self.mob_movement_paused
    }

    pub fn characters(&self) -> &[MapItemSnapshot] {
        &self.characters
    }

    pub fn update_characters(&mut self, characters: Vec<MapItemSnapshot>) {
        self.characters = characters;
    }
}
