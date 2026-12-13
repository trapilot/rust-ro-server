use hashbrown::HashMap;
use movement::path::manhattan_distance;

use crate::server::model::map_instance::MapInstance;
use crate::server::model::map_instance_view::MapInstanceView;
use crate::server::model::map_item::MapItem;
use crate::server::state::server::ServerState;

const CELL_SIZE: u16 = 20;

#[derive(Default)]
pub struct FovGrid {
    cells: HashMap<(u16, u16), Vec<(MapItem, u16, u16)>>,
}

impl FovGrid {
    pub fn build(items: impl IntoIterator<Item = (MapItem, u16, u16)>) -> Self {
        let mut cells: HashMap<(u16, u16), Vec<(MapItem, u16, u16)>> = HashMap::new();
        for (item, x, y) in items {
            cells.entry((x / CELL_SIZE, y / CELL_SIZE)).or_default().push((item, x, y));
        }
        Self { cells }
    }

    pub fn of_instance(server_state: &ServerState, map_instance: &MapInstance, view: &MapInstanceView) -> Self {
        Self::build(view.map_items().iter().filter_map(|(_, item)| {
            server_state
                .map_item_x_y_in_view(item, map_instance, view)
                .map(|position| (*item, position.x, position.y))
        }))
    }

    pub fn query_manhattan(&self, x: u16, y: u16, radius: u16) -> impl Iterator<Item = (MapItem, u16, u16)> + '_ {
        let (first_column, last_column) = (x.saturating_sub(radius) / CELL_SIZE, x.saturating_add(radius) / CELL_SIZE);
        let (first_row, last_row) = (y.saturating_sub(radius) / CELL_SIZE, y.saturating_add(radius) / CELL_SIZE);
        (first_column..=last_column)
            .flat_map(move |column| (first_row..=last_row).filter_map(move |row| self.cells.get(&(column, row))))
            .flatten()
            .filter(move |(_, item_x, item_y)| manhattan_distance(x, y, *item_x, *item_y) <= radius)
            .copied()
    }
}
