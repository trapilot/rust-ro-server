use std::collections::HashMap;

use models::item::DroppedItem;
use models::status::StatusSnapshot;
use movement::Movement;
use movement::path::manhattan_distance;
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

#[derive(Default)]
pub struct FovGrid {
    cell: u16,
    cols: u16,
    rows: u16,
    buckets: Vec<Vec<(MapItem, Position)>>,
}

impl FovGrid {
    pub fn rebuild(&mut self, x_size: u16, y_size: u16, cell: u16, items: impl Iterator<Item = (MapItem, Position)>) {
        self.cell = cell.max(1);
        self.cols = x_size.div_ceil(self.cell).max(1);
        self.rows = y_size.div_ceil(self.cell).max(1);
        self.buckets.resize_with(self.cols as usize * self.rows as usize, Vec::new);
        for bucket in self.buckets.iter_mut() {
            bucket.clear();
        }
        for (item, position) in items {
            let index = self.bucket_index(self.column_of(position.x), self.row_of(position.y));
            self.buckets[index].push((item, position));
        }
    }

    pub fn for_each_in_range(&self, x: u16, y: u16, range: u16, mut f: impl FnMut(&MapItem, Position)) {
        if self.buckets.is_empty() {
            return;
        }
        let (first_col, last_col) = (self.column_of(x.saturating_sub(range)), self.column_of(x.saturating_add(range)));
        let (first_row, last_row) = (self.row_of(y.saturating_sub(range)), self.row_of(y.saturating_add(range)));
        for row in first_row..=last_row {
            for col in first_col..=last_col {
                for (item, position) in self.buckets[self.bucket_index(col, row)].iter() {
                    if manhattan_distance(x, y, position.x, position.y) <= range {
                        f(item, *position);
                    }
                }
            }
        }
    }

    #[inline]
    fn column_of(&self, x: u16) -> u16 {
        (x / self.cell).min(self.cols - 1)
    }

    #[inline]
    fn row_of(&self, y: u16) -> u16 {
        (y / self.cell).min(self.rows - 1)
    }

    #[inline]
    fn bucket_index(&self, col: u16, row: u16) -> usize {
        row as usize * self.cols as usize + col as usize
    }
}

impl FovGrid {
    #[cfg(test)]
    pub(crate) fn bucket_capacities(&self) -> Vec<usize> {
        self.buckets.iter().map(|bucket| bucket.capacity()).collect()
    }
}
