use std::ops::RangeInclusive;

use crate::server::model::Npc;
use crate::server::model::map_item::{MapItem, MapItemType, ToMapItem};

#[derive(SettersAll, Clone, Debug)]
pub struct Warp {
    pub map_name: String,
    pub name: String,
    pub id: u32,
    pub x: u16,
    pub y: u16,
    pub x_size: u16,
    pub y_size: u16,
    pub dest_map_name: String,
    pub to_x: u16,
    pub to_y: u16,
}

impl Default for Warp {
    fn default() -> Self {
        Self::new()
    }
}

impl Warp {
    pub fn new() -> Warp {
        Warp {
            id: 0,
            name: "".to_string(),
            map_name: "".to_string(),
            x: 0,
            y: 0,
            x_size: 0,
            y_size: 0,
            dest_map_name: "".to_string(),
            to_x: 0,
            to_y: 0,
        }
    }

    pub fn area(&self, map_x_size: u16, map_y_size: u16) -> Option<(RangeInclusive<u16>, RangeInclusive<u16>)> {
        if self.x >= map_x_size || self.y >= map_y_size {
            return None;
        }
        let x_range = self.x.saturating_sub(self.x_size)..=self.x.saturating_add(self.x_size).min(map_x_size - 1);
        let y_range = self.y.saturating_sub(self.y_size)..=self.y.saturating_add(self.y_size).min(map_y_size - 1);
        Some((x_range, y_range))
    }

    pub fn covers(&self, x: u16, y: u16, map_x_size: u16, map_y_size: u16) -> bool {
        self.area(map_x_size, map_y_size)
            .is_some_and(|(x_range, y_range)| x_range.contains(&x) && y_range.contains(&y))
    }

    pub fn x(&self) -> u16 {
        self.x
    }

    pub fn y(&self) -> u16 {
        self.y
    }
}

impl Npc for Warp {
    fn get_map_name(&self) -> String {
        self.map_name.clone()
    }
}

impl ToMapItem for Warp {
    fn to_map_item(&self) -> MapItem {
        MapItem::new(self.id, 45, MapItemType::Warp)
    }
}
