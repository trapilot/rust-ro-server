use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use models::item::DroppedItem;
use models::status::StatusSnapshot;
use movement::path::manhattan_distance;
use movement::position::Position;

use crate::server::model::map_item::{MapItem, MapItemSnapshot, MapItemType, ToMapItem, ToMapItemSnapshot};
use crate::server::state::mob::Mob;
use crate::util::hasher::NoopHasherU32;

#[derive(Clone, Debug)]
pub struct MobView {
    pub id: u32,
    pub mob_id: i16,
    pub name_english: Arc<str>,
    pub x: u16,
    pub y: u16,
    pub status: Arc<StatusSnapshot>,
    pub next_step: Option<Position>,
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
        self.next_step.is_some()
    }
}

impl From<&Mob> for MobView {
    fn from(mob: &Mob) -> Self {
        Self {
            id: mob.id,
            mob_id: mob.mob_id,
            name_english: Arc::from(&*mob.name_english),
            x: mob.x,
            y: mob.y,
            status: Arc::new(StatusSnapshot::clone(&mob.status)),
            next_step: mob.movements.first().map(|movement| *movement.position()),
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
    generation: u64,
    buckets: Vec<Vec<(MapItem, Position)>>,
    previous_buckets: Vec<Vec<(MapItem, Position)>>,
    changed_at: Vec<u64>,
}

fn same_content(a: &[(MapItem, Position)], b: &[(MapItem, Position)]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b.iter()).all(|((item_a, position_a), (item_b, position_b))| {
            item_a.id() == item_b.id()
                && item_a.client_item_class() == item_b.client_item_class()
                && item_a.object_type() == item_b.object_type()
                && position_a == position_b
        })
}

impl FovGrid {
    pub fn rebuild(&mut self, x_size: u16, y_size: u16, cell: u16, items: impl Iterator<Item = (MapItem, Position)>, generation: u64) {
        let cell = cell.max(1);
        let (cols, rows) = (x_size.div_ceil(cell).max(1), y_size.div_ceil(cell).max(1));
        let bucket_count = cols as usize * rows as usize;
        let layout_changed = (cell, cols, rows) != (self.cell, self.cols, self.rows);
        (self.cell, self.cols, self.rows) = (cell, cols, rows);
        std::mem::swap(&mut self.buckets, &mut self.previous_buckets);
        self.buckets.resize_with(bucket_count, Vec::new);
        self.previous_buckets.resize_with(bucket_count, Vec::new);
        for bucket in self.buckets.iter_mut() {
            bucket.clear();
        }
        for (item, position) in items {
            let index = self.bucket_index(self.column_of(position.x), self.row_of(position.y));
            self.buckets[index].push((item, position));
        }
        for bucket in self.buckets.iter_mut() {
            bucket.sort_unstable_by_key(|(item, _)| (item.id(), item.client_item_class()));
        }
        if layout_changed {
            self.changed_at.clear();
            self.changed_at.resize(bucket_count, generation);
        } else {
            for (index, changed_at) in self.changed_at.iter_mut().enumerate() {
                if !same_content(&self.buckets[index], &self.previous_buckets[index]) {
                    *changed_at = generation;
                }
            }
        }
        self.generation = generation;
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn unchanged_since(&self, x: u16, y: u16, range: u16, generation: u64) -> bool {
        if self.buckets.is_empty() {
            return false;
        }
        let (first_col, last_col) = (self.column_of(x.saturating_sub(range)), self.column_of(x.saturating_add(range)));
        let (first_row, last_row) = (self.row_of(y.saturating_sub(range)), self.row_of(y.saturating_add(range)));
        (first_row..=last_row).all(|row| (first_col..=last_col).all(|col| self.changed_at[self.bucket_index(col, row)] <= generation))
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

    pub fn for_each_in_square(&self, x: u16, y: u16, radius: u16, mut f: impl FnMut(&MapItem, Position)) {
        if self.buckets.is_empty() {
            return;
        }
        let (first_col, last_col) = (
            self.column_of(x.saturating_sub(radius)),
            self.column_of(x.saturating_add(radius)),
        );
        let (first_row, last_row) = (self.row_of(y.saturating_sub(radius)), self.row_of(y.saturating_add(radius)));
        for row in first_row..=last_row {
            for col in first_col..=last_col {
                for (item, position) in self.buckets[self.bucket_index(col, row)].iter() {
                    if position.x.abs_diff(x).max(position.y.abs_diff(y)) <= radius {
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

#[derive(Default)]
pub struct FovScratch {
    pub candidates: Vec<(MapItem, Position)>,
    pub view: HashSet<MapItem>,
}
