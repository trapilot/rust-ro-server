use movement::path::manhattan_distance;

use crate::server::model::fov_grid::FovGrid;
use crate::server::model::map_item::{MapItem, MapItemType};

const RADIUS: u16 = 20;

fn item(id: u32, x: u16, y: u16) -> (MapItem, u16, u16) {
    (MapItem::new(id, 0, MapItemType::Mob), x, y)
}

fn ids_in_range(grid: &FovGrid, x: u16, y: u16) -> Vec<u32> {
    let mut ids: Vec<u32> = grid.query_manhattan(x, y, RADIUS).map(|(item, ..)| item.id()).collect();
    ids.sort_unstable();
    ids
}

fn brute_force(items: &[(MapItem, u16, u16)], x: u16, y: u16) -> Vec<u32> {
    let mut ids: Vec<u32> = items
        .iter()
        .filter(|(_, ix, iy)| manhattan_distance(x, y, *ix, *iy) <= RADIUS)
        .map(|(item, ..)| item.id())
        .collect();
    ids.sort_unstable();
    ids
}

#[test]
fn fov_grid_matches_brute_force() {
    // Given 2000 seeded points on a 400x400 map
    let mut rng = fastrand::Rng::with_seed(42);
    let items: Vec<(MapItem, u16, u16)> = (0..2000).map(|id| item(id + 1, rng.u16(0..400), rng.u16(0..400))).collect();
    let grid = FovGrid::build(items.clone());
    // When / Then 200 queries return exactly the brute-force result
    for _ in 0..200 {
        let (x, y) = (rng.u16(0..400), rng.u16(0..400));
        assert_eq!(ids_in_range(&grid, x, y), brute_force(&items, x, y), "query at {x},{y}");
    }
}

#[test]
fn fov_grid_cell_boundaries() {
    // Given items around cell edges (cell size 20) and the map origin
    let items = vec![
        item(1, 0, 0),
        item(2, 19, 0),
        item(3, 20, 0),
        item(4, 40, 0),
        item(5, 39, 1),
        item(6, 41, 0),
        item(7, 20, 20),
        item(8, 0, 20),
        item(9, 10, 10),
        item(10, 60, 60),
    ];
    let grid = FovGrid::build(items.clone());
    // When / Then queries on and around the edges match brute force, including
    // distance exactly 20 and 21
    for (x, y) in [
        (0, 0),
        (19, 0),
        (20, 0),
        (20, 20),
        (19, 19),
        (40, 0),
        (21, 0),
        (0, 40),
        (60, 61),
        (59, 59),
    ] {
        assert_eq!(ids_in_range(&grid, x, y), brute_force(&items, x, y), "query at {x},{y}");
    }
    assert_eq!(ids_in_range(&grid, 0, 0), vec![1, 2, 3, 8, 9]);
}
