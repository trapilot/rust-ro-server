use std::collections::BTreeSet;
use std::sync::Arc;

use models::enums::EnumWithMaskValueU16;
use models::enums::cell::CellType;

use crate::server::model::map::Map;
use crate::server::model::map_instance::MapInstance;
use crate::server::model::map_item::MapItems;
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::model::warp::Warp;
use crate::tests::common::map_instance_helper::create_named_map_instance_with_warps;
use crate::tests::server_service_test::before_each;

fn warp(x: u16, y: u16, x_size: u16, y_size: u16) -> Warp {
    let mut warp = Warp::new();
    warp.x = x;
    warp.y = y;
    warp.x_size = x_size;
    warp.y_size = y_size;
    warp
}

fn map_with(warps: Vec<Warp>, x_size: u16, y_size: u16) -> Map {
    let warps = warps
        .into_iter()
        .enumerate()
        .map(|(index, mut warp)| {
            warp.id = index as u32 + 1;
            warp
        })
        .collect();
    Map::new(
        x_size,
        y_size,
        x_size as i32 * y_size as i32,
        "warp_area".to_string(),
        "warp_area.gat".to_string(),
        warps,
        Default::default(),
        Default::default(),
    )
}

fn flagged_cells(map: &Map) -> Vec<u16> {
    let mut cells = vec![CellType::Walkable.as_flag(); map.x_size() as usize * map.y_size() as usize];
    map.set_warp_cells(&mut cells, &mut MapItems::new(0));
    cells
}

fn flagged(warps: Vec<Warp>, x_size: u16, y_size: u16) -> BTreeSet<(u16, u16)> {
    let map = map_with(warps, x_size, y_size);
    let cells = flagged_cells(&map);
    let mut result = BTreeSet::new();
    for y in 0..y_size {
        for x in 0..x_size {
            if cells[x as usize + y as usize * x_size as usize] & CellType::Warp.as_flag() != 0 {
                result.insert((x, y));
            }
        }
    }
    result
}

fn rectangle(xs: std::ops::RangeInclusive<u16>, ys: std::ops::RangeInclusive<u16>) -> BTreeSet<(u16, u16)> {
    let mut result = BTreeSet::new();
    for y in ys {
        for x in xs.clone() {
            result.insert((x, y));
        }
    }
    result
}

fn instance_with(warps: Vec<Warp>, x_size: u16, y_size: u16) -> MapInstance {
    let ctx = before_each();
    let flag_map = map_with(warps.clone(), x_size, y_size);
    let cells = flagged_cells(&flag_map);
    let warps = (0..warps.len()).map(|i| flag_map.warps()[i].clone()).collect();
    create_named_map_instance_with_warps(
        "warp_area",
        x_size,
        y_size,
        cells,
        warps,
        ctx.client_notification_sender.clone(),
        Arc::new(TasksQueue::new()),
    )
}

#[test]
fn warp_span_one_flags_three_by_three() {
    assert_eq!(flagged(vec![warp(10, 10, 1, 1)], 50, 50), rectangle(9..=11, 9..=11));
}

#[test]
fn warp_zero_span_flags_its_cell() {
    assert_eq!(flagged(vec![warp(30, 30, 0, 0)], 50, 50), rectangle(30..=30, 30..=30));
}

#[test]
fn warp_at_right_edge_does_not_wrap() {
    let cells = flagged(vec![warp(19, 5, 2, 1)], 20, 20);

    assert_eq!(cells, rectangle(17..=19, 4..=6));
    assert!(!cells.contains(&(0, 5)) && !cells.contains(&(0, 6)));
}

#[test]
fn warp_at_bottom_edge_does_not_panic() {
    assert_eq!(flagged(vec![warp(5, 19, 1, 2)], 20, 20), rectangle(4..=6, 17..=19));
}

#[test]
fn warp_at_low_edge_saturates() {
    let warps = vec![warp(0, 5, 1, 1)];

    assert_eq!(flagged(warps.clone(), 20, 20), rectangle(0..=1, 4..=6));
    assert!(instance_with(warps, 20, 20).get_warp_at(0, 4).is_some());
}

#[test]
fn warp_flag_matches_get_warp_at() {
    let mut rng = fastrand::Rng::with_seed(42);
    for round in 0..200 {
        let (x_size, y_size) = match round {
            0 => (1, 1),
            _ => (rng.u16(1..=24), rng.u16(1..=24)),
        };
        let warps = (0..rng.usize(1..=4))
            .map(|_| warp(rng.u16(0..x_size + 3), rng.u16(0..y_size + 3), rng.u16(0..=3), rng.u16(0..=3)))
            .collect::<Vec<_>>();
        let instance = instance_with(warps.clone(), x_size, y_size);
        let flags = flagged(warps, x_size, y_size);

        for y in 0..y_size {
            for x in 0..x_size {
                assert_eq!(
                    flags.contains(&(x, y)),
                    instance.get_warp_at(x, y).is_some(),
                    "round {round} map {x_size}x{y_size} cell ({x},{y})"
                );
            }
        }
    }
}
