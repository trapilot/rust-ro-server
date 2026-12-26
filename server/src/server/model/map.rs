use log::warn;
use models::enums::EnumWithMaskValueU16;
use models::enums::cell::CellType;

use crate::server::model::map_item::{MapItems, ToMapItem};
use crate::server::model::mob_spawn::MobSpawn;
use crate::server::model::path::{DIR_EAST, DIR_NORTH, DIR_SOUTH, DIR_WEST, allowed_dirs, is_direction};
use crate::server::model::script::Script;
use crate::server::model::warp::Warp;
use crate::util::coordinate;

pub static MAP_EXT: &str = ".gat";
pub const RANDOM_CELL: (u16, u16) = (u16::MAX, u16::MAX);

pub struct Map {
    x_size: u16,
    y_size: u16,
    length: i32,
    name: String,
    name_with_ext: String,
    warps: Vec<Warp>,
    mob_spawns: Vec<MobSpawn>,
    scripts: Vec<Script>,
}

impl Map {
    pub fn new(
        x_size: u16,
        y_size: u16,
        length: i32,
        name: String,
        name_with_ext: String,
        warps: Vec<Warp>,
        mob_spawns: Vec<MobSpawn>,
        scripts: Vec<Script>,
    ) -> Self {
        Self {
            x_size,
            y_size,
            length,
            name,
            name_with_ext,
            warps,
            mob_spawns,
            scripts,
        }
    }

    pub fn is_walkable_cell(cells: &[u16], x_size: u16, y_size: u16, x: u16, y: u16) -> bool {
        x < x_size
            && y < y_size
            && cells
                .get(coordinate::get_cell_index_of(x, y, x_size))
                .is_some_and(|cell| cell & CellType::Walkable.as_flag() != 0)
    }

    pub fn find_nearest_walkable_cell(cells: &[u16], x_size: u16, y_size: u16, x: u16, y: u16) -> Option<(u16, u16)> {
        if x_size == 0 || y_size == 0 {
            return None;
        }
        let x = x.min(x_size - 1) as i32;
        let y = y.min(y_size - 1) as i32;
        let walkable = |cx: i32, cy: i32| {
            (0..x_size as i32).contains(&cx)
                && (0..y_size as i32).contains(&cy)
                && Self::is_walkable_cell(cells, x_size, y_size, cx as u16, cy as u16)
        };
        for radius in 0..=x_size.max(y_size) as i32 {
            for dy in -radius..=radius {
                let step = if dy.abs() == radius { 1 } else { (2 * radius).max(1) };
                let mut dx = -radius;
                while dx <= radius {
                    if walkable(x + dx, y + dy) {
                        return Some(((x + dx) as u16, (y + dy) as u16));
                    }
                    dx += step;
                }
            }
        }
        None
    }

    pub fn find_random_walkable_cell(cells: &[u16], x_size: u16) -> Option<(u16, u16)> {
        const RANDOM_ATTEMPTS: usize = 64;
        if cells.is_empty() {
            return None;
        }
        let is_walkable = |index: usize| cells[index] & CellType::Walkable.as_flag() != 0;
        let mut rng = fastrand::Rng::new();
        for _ in 0..RANDOM_ATTEMPTS {
            let index = rng.usize(0..cells.len());
            if is_walkable(index) {
                return Some(coordinate::get_pos_of(index as u32, x_size));
            }
        }
        let start = rng.usize(0..cells.len());
        (0..cells.len())
            .map(|offset| (start + offset) % cells.len())
            .find(|&index| is_walkable(index))
            .map(|index| coordinate::get_pos_of(index as u32, x_size))
    }

    pub fn find_random_free_cell_around(cells: &[u16], x_size: u16, y_size: u16, x: u16, y: u16, rng: &mut fastrand::Rng) -> (u16, u16) {
        let mut candidates: Vec<(u16, u16)> = Vec::with_capacity(9);
        for candidate_y in y.saturating_sub(1)..=y.saturating_add(1) {
            for candidate_x in x.saturating_sub(1)..=x.saturating_add(1) {
                if Self::is_walkable_cell(cells, x_size, y_size, candidate_x, candidate_y) {
                    candidates.push((candidate_x, candidate_y));
                }
            }
        }
        if !candidates.is_empty() {
            return candidates[rng.usize(0..candidates.len())];
        }
        Self::find_nearest_walkable_cell(cells, x_size, y_size, x, y)
            .unwrap_or((x.min(x_size.saturating_sub(1)), y.min(y_size.saturating_sub(1))))
    }

    pub fn find_random_walkable_cell_in_max_range(
        cells: &[u16],
        x_size: u16,
        y_size: u16,
        x: u16,
        y: u16,
        max_range: usize,
    ) -> Option<(u16, u16)> {
        let mut rng = fastrand::Rng::new();
        let max_range = max_range as u16;
        let allowed_dirs = allowed_dirs(x_size, y_size, x, y);
        let mut directions = vec![
            DIR_NORTH,
            DIR_SOUTH,
            DIR_EAST,
            DIR_WEST,
            DIR_SOUTH | DIR_EAST,
            DIR_SOUTH | DIR_WEST,
            DIR_NORTH | DIR_EAST,
            DIR_NORTH | DIR_WEST,
        ];
        let mut dest_x = x;
        let mut dest_y = y;
        let max_iter = 3;
        let mut i = 0;
        loop {
            let random_index = rng.usize(0..directions.len());
            let direction = *directions.get(random_index).unwrap();
            if is_direction(allowed_dirs, direction) {
                loop {
                    if i > max_iter {
                        return None;
                    }
                    let mut random_x = rng.u16(0..=max_range);
                    if x < random_x {
                        random_x = rng.u16(0..=x);
                    }
                    let mut random_y = rng.u16(0..=max_range);
                    if y < random_y {
                        random_y = rng.u16(0..=y);
                    }
                    if direction == DIR_NORTH {
                        dest_y = y + random_y;
                    } else if direction == DIR_SOUTH {
                        dest_y = y - random_y;
                    } else if direction == DIR_EAST {
                        dest_x = x + random_x;
                    } else if direction == DIR_WEST {
                        dest_x = x - random_x;
                    } else if direction == DIR_SOUTH | DIR_EAST {
                        dest_y = y - random_y;
                        dest_x = x + random_x;
                    } else if direction == DIR_SOUTH | DIR_WEST {
                        dest_y = y - random_y;
                        dest_x = x - random_x;
                    } else if direction == DIR_NORTH | DIR_EAST {
                        dest_y = y + random_y;
                        dest_x = x + random_x;
                    } else if direction == DIR_NORTH | DIR_WEST {
                        dest_y = y + random_y;
                        dest_x = x - random_x;
                    }
                    if dest_x >= x_size {
                        dest_x = x_size - 1;
                    }
                    if dest_y >= y_size {
                        dest_y = y_size - 1;
                    }
                    if cells.get(coordinate::get_cell_index_of(dest_x, dest_y, x_size)).unwrap() & CellType::Walkable.as_flag() == 1 {
                        return Some((dest_x, dest_y));
                    }
                    i += 1;
                }
            } else {
                directions.swap_remove(random_index);
            }
        }
    }

    pub fn set_warp_cells(&self, cells: &mut [u16], map_items: &mut MapItems) {
        for warp in self.warps.iter() {
            let Some((x_range, y_range)) = warp.area(self.x_size, self.y_size) else {
                warn!(
                    "warp {} on {} has its center ({}, {}) outside of the map, ignored",
                    warp.name, self.name, warp.x, warp.y
                );
                continue;
            };
            map_items.insert(warp.id, warp.to_map_item());
            for y in y_range {
                for x in x_range.clone() {
                    let index = coordinate::get_cell_index_of(x, y, self.x_size);
                    if let Some(cell) = cells.get_mut(index) {
                        *cell |= CellType::Warp.as_flag();
                    }
                }
            }
        }
    }

    pub fn set_warps(&mut self, warps: &[Warp], map_item_ids: &mut MapItems) {
        let warps = warps
            .iter()
            .map(|warp| {
                let mut warp = warp.clone();
                warp.set_id(map_item_ids.generate_id());
                warp
            })
            .collect::<Vec<Warp>>();
        self.warps = warps;
    }

    pub fn set_mob_spawns(&mut self, mob_spawns: &[MobSpawn]) {
        self.mob_spawns = mob_spawns.to_vec();
    }

    pub fn set_scripts(&mut self, scripts: &[Script], map_item_ids: &mut MapItems) {
        self.scripts = scripts
            .iter()
            .map(|script| {
                let mut script = script.clone();
                script.set_id(map_item_ids.generate_id());
                script
            })
            .collect::<Vec<Script>>();
    }

    pub fn name_without_ext(map_name: &str) -> String {
        map_name.replace(MAP_EXT, "")
    }

    pub fn x_size(&self) -> u16 {
        self.x_size
    }

    pub fn y_size(&self) -> u16 {
        self.y_size
    }

    pub fn length(&self) -> i32 {
        self.length
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn name_with_ext(&self) -> &str {
        &self.name_with_ext
    }

    pub fn warps(&self) -> &Vec<Warp> {
        &self.warps
    }

    pub fn mob_spawns(&self) -> &Vec<MobSpawn> {
        &self.mob_spawns
    }

    pub fn scripts(&self) -> &Vec<Script> {
        &self.scripts
    }
}
