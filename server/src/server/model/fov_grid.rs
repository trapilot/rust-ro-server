use hashbrown::HashMap;

use crate::server::model::map_instance::MapInstance;
use crate::server::model::map_instance_view::MapInstanceView;
use crate::server::model::map_item::MapItem;
use crate::server::state::server::ServerState;

#[derive(Default)]
pub struct FovGrid {
    cells: HashMap<(u16, u16), Vec<(MapItem, u16, u16)>>,
}

impl FovGrid {
    pub fn build(_items: impl IntoIterator<Item = (MapItem, u16, u16)>) -> Self {
        todo!()
    }

    pub fn of_instance(_server_state: &ServerState, _map_instance: &MapInstance, _view: &MapInstanceView) -> Self {
        Self::default()
    }

    pub fn query_manhattan(&self, _x: u16, _y: u16, _radius: u16) -> impl Iterator<Item = (MapItem, u16, u16)> + '_ {
        let _ = &self.cells;
        todo!();
        #[allow(unreachable_code)]
        std::iter::empty()
    }
}
