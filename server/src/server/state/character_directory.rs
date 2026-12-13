use std::collections::HashMap;

use crate::server::model::fov_grid::FovGrid;
use crate::server::state::character::Character;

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
    grids: HashMap<(String, u8), FovGrid>,
}

impl CharacterDirectory {
    pub fn build<'a>(_characters: impl IntoIterator<Item = &'a Character>) -> Self {
        todo!()
    }

    pub fn get(&self, _char_id: u32) -> Option<&CharacterView> {
        todo!()
    }

    pub fn players_in_fov(&self, _map_name: &str, _instance: u8, _x: u16, _y: u16, _radius: u16, _exclude: Option<u32>) -> Vec<u32> {
        todo!()
    }

    pub fn players_on_map(&self, _map_name: &str, _instance: u8) -> Vec<u32> {
        todo!()
    }
}
