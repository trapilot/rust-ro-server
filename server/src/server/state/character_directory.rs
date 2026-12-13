use std::collections::HashMap;

use crate::server::model::fov_grid::FovGrid;
use crate::server::model::map_item::{MapItem, ToMapItem};
use crate::server::state::character::Character;

type MapKey = (String, u8);
type PlacedItem = (MapItem, u16, u16);

fn without_map_ext(map_name: &str) -> &str {
    map_name.strip_suffix(".gat").unwrap_or(map_name)
}

#[derive(Clone, Debug, PartialEq)]
pub struct CharacterView {
    pub char_id: u32,
    pub account_id: u32,
    pub name: String,
    pub map_name: String,
    pub map_instance: u8,
    pub x: u16,
    pub y: u16,
}

#[derive(Default)]
pub struct CharacterDirectory {
    by_char: HashMap<u32, CharacterView>,
    grids: HashMap<MapKey, FovGrid>,
}

impl CharacterDirectory {
    pub fn build<'a>(characters: impl IntoIterator<Item = &'a Character>) -> Self {
        let mut by_char = HashMap::new();
        let mut items_by_map: HashMap<MapKey, Vec<PlacedItem>> = HashMap::new();
        for character in characters {
            let view = CharacterView {
                char_id: character.char_id,
                account_id: character.account_id,
                name: character.name.clone(),
                map_name: without_map_ext(character.current_map_name()).to_string(),
                map_instance: character.current_map_instance(),
                x: character.x(),
                y: character.y(),
            };
            items_by_map
                .entry((view.map_name.clone(), view.map_instance))
                .or_default()
                .push((character.to_map_item(), view.x, view.y));
            by_char.insert(view.char_id, view);
        }
        let grids = items_by_map.into_iter().map(|(key, items)| (key, FovGrid::build(items))).collect();
        Self { by_char, grids }
    }

    pub fn get(&self, char_id: u32) -> Option<&CharacterView> {
        self.by_char.get(&char_id)
    }

    pub fn players_in_fov(&self, map_name: &str, instance: u8, x: u16, y: u16, radius: u16, exclude: Option<u32>) -> Vec<u32> {
        let Some(grid) = self.grids.get(&(without_map_ext(map_name).to_string(), instance)) else {
            return Vec::new();
        };
        grid.query_manhattan(x, y, radius)
            .map(|(item, ..)| item.id())
            .filter(|char_id| Some(*char_id) != exclude)
            .collect()
    }

    pub fn players_on_map(&self, map_name: &str, instance: u8) -> Vec<u32> {
        self.by_char
            .values()
            .filter(|view| view.map_name == without_map_ext(map_name) && view.map_instance == instance)
            .map(|view| view.char_id)
            .collect()
    }
}
