use std::collections::HashSet;
use std::time::Duration;

use models::item::DroppedItem;
use movement::position::Position;
use packets::packets::{Packet, PacketZcItemEntry, PacketZcNotifyStandEntry, PacketZcNotifyVanish};

use crate::server::model::map_item::{MapItem, MapItemType, ToMapItem};
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::state::map_instance_view::FovGrid;
use crate::tests::character_service_tests::{CharacterServiceTestContext, before_each, before_each_with_latch};
use crate::tests::common::character_helper::create_character;
use crate::tests::common::map_instance_helper::create_empty_map_instance_state;
use crate::tests::common::mob_helper::create_mob_at_position;
use crate::tests::common::mocked_repository;
use crate::tests::common::server_helper::create_empty_server_state;

const X_SIZE: u16 = 100;
const Y_SIZE: u16 = 100;
const OBSERVER_ID: u32 = 150_000;

pub(crate) fn player_fov() -> u16 {
    GlobalConfigService::instance().config().game.player_fov
}

pub(crate) struct Lcg(pub(crate) u64);

impl Lcg {
    pub(crate) fn next(&mut self, bound: u32) -> u32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) as u32) % bound
    }
}

fn item_type(index: u32) -> MapItemType {
    match index % 5 {
        0 => MapItemType::Mob,
        1 => MapItemType::Npc,
        2 => MapItemType::Warp,
        3 => MapItemType::DroppedItem,
        _ => MapItemType::Character,
    }
}

fn random_items(rng: &mut Lcg, count: u32) -> Vec<(MapItem, Position)> {
    let edge = [0, 1, X_SIZE - 2, X_SIZE - 1];
    (0..count)
        .map(|i| {
            let x = if rng.next(4) == 0 {
                edge[rng.next(4) as usize]
            } else {
                rng.next(X_SIZE as u32) as u16
            };
            let y = if rng.next(4) == 0 {
                edge[rng.next(4) as usize]
            } else {
                rng.next(Y_SIZE as u32) as u16
            };
            (
                MapItem::new(1000 + i, 1002, item_type(i)),
                Position { x, y, dir: (i % 8) as u16 },
            )
        })
        .collect()
}

fn grid_of(items: &[(MapItem, Position)], cell: u16) -> FovGrid {
    let mut grid = FovGrid::default();
    grid.rebuild(X_SIZE, Y_SIZE, cell, items.iter().copied(), 0);
    grid
}

fn brute_force_ids(items: &[(MapItem, Position)], x: u16, y: u16, fov: u16, excluded_id: u32) -> HashSet<u32> {
    items
        .iter()
        .filter(|(item, position)| {
            item.id() != excluded_id && (position.x as i32 - x as i32).abs() + (position.y as i32 - y as i32).abs() <= fov as i32
        })
        .map(|(item, _)| item.id())
        .collect()
}

fn grid_ids(grid: &FovGrid, x: u16, y: u16, range: u16) -> HashSet<u32> {
    let mut ids = HashSet::new();
    grid.for_each_in_range(x, y, range, |item, _| {
        ids.insert(item.id());
    });
    ids
}

fn observer_at(x: u16, y: u16) -> crate::server::state::character::Character {
    let mut observer = create_character();
    observer.char_id = OBSERVER_ID;
    observer.update_position(x, y);
    observer
}

fn only_notification_packet(context: &CharacterServiceTestContext) -> Box<dyn Packet> {
    context
        .test_context
        .increment_latch()
        .wait_expected_count_with_timeout(1, Duration::from_millis(500));
    let notifications = context.test_context.received_notification();
    let notifications = notifications.lock().unwrap();
    assert_eq!(notifications.len(), 1);
    notifications[0].packet().unwrap()
}

#[test]
fn fov_grid_matches_brute_force() {
    let context = before_each(mocked_repository());
    let fov = player_fov();
    let server_state = create_empty_server_state();
    let view = create_empty_map_instance_state().to_view();
    for seed in 0..50u64 {
        let mut rng = Lcg(seed + 1);
        let items = random_items(&mut rng, 150);
        let grid = grid_of(&items, fov.max(1));
        let mut observer = observer_at(rng.next(X_SIZE as u32) as u16, rng.next(Y_SIZE as u32) as u16);
        let expected = brute_force_ids(&items, observer.x(), observer.y(), fov, OBSERVER_ID);

        context
            .character_service
            .load_units_in_fov(&server_state, &mut observer, &view, &grid);

        let seen: HashSet<u32> = observer.map_view.iter().map(|item| item.id()).collect();
        assert_eq!(seen, expected, "seed {seed}");
    }
}

#[test]
fn fov_grid_excludes_the_observer_itself() {
    let context = before_each(mocked_repository());
    let observer_item = MapItem::new(OBSERVER_ID, 0, MapItemType::Character);
    let items = [(observer_item, Position { x: 10, y: 10, dir: 0 })];
    let mut observer = observer_at(10, 10);

    context.character_service.load_units_in_fov(
        &create_empty_server_state(),
        &mut observer,
        &create_empty_map_instance_state().to_view(),
        &grid_of(&items, 20),
    );

    assert!(observer.map_view.is_empty());
}

#[test]
fn fov_spawn_packets_unchanged() {
    let context = before_each_with_latch(mocked_repository(), 1);
    let mob = create_mob_at_position(82_322, "PORING", 52, 50);
    let mob_item = mob.to_map_item();
    let mut state = create_empty_map_instance_state();
    state.insert_mob(mob.clone());
    let dropped = DroppedItem {
        map_item_id: 82_400,
        item_id: 512,
        location: Position { x: 53, y: 50, dir: 0 },
        sub_location: Position { x: 1, y: 2, dir: 0 },
        owner_id: None,
        dropped_at: 1000,
        amount: 3,
        is_identified: true,
    };
    state.insert_dropped_item(dropped.clone());
    let view = state.to_view();
    let npc_item = MapItem::new(82_500, 111, MapItemType::Npc);
    let npc_position = Position { x: 54, y: 50, dir: 6 };
    let dropped_item = MapItem::new(dropped.map_item_id, 0, MapItemType::DroppedItem);

    let mut observer = observer_at(50, 50);
    context.character_service.load_units_in_fov(
        &create_empty_server_state(),
        &mut observer,
        &view,
        &grid_of(&[(mob_item, Position { x: 52, y: 50, dir: 3 })], 20),
    );
    let packet = only_notification_packet(&context);
    let entry = packet.as_any().downcast_ref::<PacketZcNotifyStandEntry>().unwrap();
    assert_eq!(entry.gid, mob.id);
    assert_eq!(entry.job, mob_item.client_item_class());
    assert_eq!(entry.objecttype, MapItemType::Mob.value() as u8);
    assert_eq!(entry.pos_dir, Position { x: 52, y: 50, dir: 3 }.to_pos());
    assert_eq!(entry.clevel, 3);
    assert_eq!(entry.speed, mob.status.speed() as i16);
    assert_eq!(entry.hp, mob.status.hp());
    assert_eq!(entry.max_hp, mob.status.max_hp());

    let context = before_each_with_latch(mocked_repository(), 1);
    let mut observer = observer_at(50, 50);
    context.character_service.load_units_in_fov(
        &create_empty_server_state(),
        &mut observer,
        &view,
        &grid_of(&[(npc_item, npc_position)], 20),
    );
    let packet = only_notification_packet(&context);
    let entry = packet.as_any().downcast_ref::<PacketZcNotifyStandEntry>().unwrap();
    assert_eq!(entry.gid, npc_item.id());
    assert_eq!(entry.job, 111);
    assert_eq!(entry.objecttype, MapItemType::Npc.value() as u8);
    assert_eq!(entry.pos_dir, npc_position.to_pos());

    let context = before_each_with_latch(mocked_repository(), 1);
    let mut observer = observer_at(50, 50);
    context.character_service.load_units_in_fov(
        &create_empty_server_state(),
        &mut observer,
        &view,
        &grid_of(&[(dropped_item, Position { x: 53, y: 50, dir: 0 })], 20),
    );
    let packet = only_notification_packet(&context);
    let entry = packet.as_any().downcast_ref::<PacketZcItemEntry>().unwrap();
    assert_eq!(entry.itaid, dropped.map_item_id);
    assert_eq!(entry.itid, dropped.item_id as u16);
    assert_eq!((entry.x_pos, entry.y_pos), (53, 50));
    assert_eq!((entry.sub_x, entry.sub_y), (1, 2));
    assert_eq!(entry.count, 3);
}

#[test]
fn fov_vanish_behaviour_unchanged() {
    let context = before_each_with_latch(mocked_repository(), 1);
    let mut observer = observer_at(50, 50);
    let mut left_fov = create_character();
    left_fov.char_id = OBSERVER_ID + 1;
    left_fov.update_position(90, 50);
    let mut removed = create_character();
    removed.char_id = OBSERVER_ID + 2;
    let left_fov_item = left_fov.to_map_item();
    let removed_item = removed.to_map_item();
    observer.map_view.insert(left_fov_item);
    observer.map_view.insert(removed_item);
    let mut server_state = create_empty_server_state();
    server_state
        .insert_character(left_fov)
        .unwrap_or_else(|_| panic!("character inserted"));

    context.character_service.load_units_in_fov(
        &server_state,
        &mut observer,
        &create_empty_map_instance_state().to_view(),
        &grid_of(&[], 20),
    );

    let packet = only_notification_packet(&context);
    let vanish = packet.as_any().downcast_ref::<PacketZcNotifyVanish>().unwrap();
    assert_eq!(vanish.gid, left_fov_item.id());
    assert!(observer.map_view.is_empty());
}

#[test]
fn fov_grid_edges_and_zero_range() {
    let mut rng = Lcg(7);
    let items = random_items(&mut rng, 400);
    for range in [0u16, 20] {
        let grid = grid_of(&items, range.max(1));
        for (x, y) in [
            (0, 0),
            (X_SIZE - 1, Y_SIZE - 1),
            (0, Y_SIZE - 1),
            (X_SIZE - 1, 0),
            (X_SIZE + 5, Y_SIZE + 5),
        ] {
            assert_eq!(
                grid_ids(&grid, x, y, range),
                brute_force_ids(&items, x, y, range, u32::MAX),
                "range {range} at {x},{y}"
            );
        }
    }
}

#[test]
fn fov_grid_keeps_item_outside_map_in_boundary_bucket() {
    let outside = (
        MapItem::new(1, 0, MapItemType::Npc),
        Position {
            x: X_SIZE + 3,
            y: Y_SIZE + 3,
            dir: 0,
        },
    );
    let grid = grid_of(&[outside], 20);

    assert_eq!(grid_ids(&grid, X_SIZE - 1, Y_SIZE - 1, 20), HashSet::from([1]));
    assert!(grid_ids(&grid, 0, 0, 20).is_empty());
}

#[test]
fn fov_grid_reuses_buckets() {
    let mut rng = Lcg(3);
    let items = random_items(&mut rng, 300);
    let mut grid = grid_of(&items, 20);
    let first = grid.bucket_capacities();

    grid.rebuild(X_SIZE, Y_SIZE, 20, items.iter().copied(), 0);

    let second = grid.bucket_capacities();
    assert_eq!(first.len(), second.len());
    assert!(first.iter().zip(second.iter()).all(|(before, after)| after >= before));
    assert_eq!(first.iter().sum::<usize>(), second.iter().sum::<usize>());
}

mod incremental_fov {
    use std::collections::{HashMap, HashSet};
    use std::sync::Arc;

    use models::enums::EnumWithMaskValueU16;
    use models::enums::cell::CellType;
    use models::item::DroppedItem;
    use movement::Movable;
    use movement::position::Position;
    use packets::packets::{PacketZcItemDisappear, PacketZcItemEntry, PacketZcNotifyStandEntry, PacketZcNotifyVanish};

    use crate::server::model::events::game_event::GameEvent;
    use crate::server::model::map_item::ToMapItem;
    use crate::server::model::tasks_queue::TasksQueue;
    use crate::tests::action_harness::*;
    use crate::tests::common::map_instance_helper::create_named_map_instance_with_cells;
    use crate::tests::common::mob_helper::create_mob_at_position;
    use crate::tests::fov_grid_test::{Lcg, player_fov};

    const OTHER_MAP: &str = "Geffen";
    const CHARS: u32 = 50;
    const TICKS: u128 = 200;

    struct Static {
        id: u32,
        map: &'static str,
        x: u16,
        y: u16,
    }

    fn dropped(id: u32, x: u16, y: u16) -> DroppedItem {
        DroppedItem {
            map_item_id: id,
            item_id: 512,
            location: Position { x, y, dir: 0 },
            sub_location: Position { x: 1, y: 2, dir: 0 },
            owner_id: None,
            dropped_at: 1000,
            amount: 1,
            is_identified: true,
        }
    }

    fn events_by_viewer(world: &World) -> HashMap<(u32, u32), Vec<bool>> {
        std::thread::sleep(std::time::Duration::from_millis(100));
        let notifications = world.ctx.test_context.received_notification();
        let guard = notifications.lock().unwrap();
        let mut events: HashMap<(u32, u32), Vec<bool>> = HashMap::new();
        for notification in guard.iter() {
            let crate::server::model::events::client_notification::Notification::Char(char_notification) = notification else {
                continue;
            };
            let viewer = char_notification.char_id();
            for packet in split_packets(notification) {
                let any = packet.as_any();
                let seen = if let Some(p) = any.downcast_ref::<PacketZcNotifyStandEntry>() {
                    Some((p.gid, true))
                } else if let Some(p) = any.downcast_ref::<PacketZcItemEntry>() {
                    Some((p.itaid, true))
                } else if let Some(p) = any.downcast_ref::<PacketZcNotifyVanish>() {
                    Some((p.gid, false))
                } else {
                    any.downcast_ref::<PacketZcItemDisappear>().map(|p| (p.itaid, false))
                };
                if let Some((gid, appeared)) = seen {
                    events.entry((viewer, gid)).or_default().push(appeared);
                }
            }
        }
        events
    }

    #[test]
    fn fov_incremental_matches_brute_force() {
        let world = world(&[], None);
        let other = Arc::new(create_named_map_instance_with_cells(
            OTHER_MAP,
            SIZE as u16,
            SIZE as u16,
            vec![CellType::Walkable.as_flag(); SIZE * SIZE + 1],
            world.ctx.client_notification_sender.clone(),
            Arc::new(TasksQueue::new()),
        ));
        world
            .ctx
            .server
            .state_mut()
            .map_instances_mut()
            .entry(OTHER_MAP.to_string())
            .or_default()
            .push(other.clone());
        let fov = player_fov() as i32;
        let mut rng = Lcg(7);
        let coord = |rng: &mut Lcg| 20 + rng.next(60) as u16;

        let mut statics: Vec<Static> = vec![];
        for i in 0..8u32 {
            let (x, y) = (coord(&mut rng), coord(&mut rng));
            world
                .instance
                .state_mut()
                .insert_mob(create_mob_at_position(80_000 + i, "PORING", x, y));
            statics.push(Static {
                id: 80_000 + i,
                map: "Prontera",
                x,
                y,
            });
        }
        for i in 0..4u32 {
            let (x, y) = (coord(&mut rng), coord(&mut rng));
            world.instance.state_mut().insert_dropped_item(dropped(81_000 + i, x, y));
            statics.push(Static {
                id: 81_000 + i,
                map: "Prontera",
                x,
                y,
            });
        }
        let (x, y) = (coord(&mut rng), coord(&mut rng));
        other.state_mut().insert_mob(create_mob_at_position(82_000, "PORING", x, y));
        statics.push(Static {
            id: 82_000,
            map: OTHER_MAP,
            x,
            y,
        });
        other.publish_view();

        let ids: Vec<u32> = (0..CHARS).map(|i| 150_000 + i).collect();
        for id in &ids {
            let (x, y) = (coord(&mut rng), coord(&mut rng));
            add_viewer(&world, *id, x, y);
        }

        let mut previous: HashMap<u32, HashSet<u32>> = ids.iter().map(|id| (*id, HashSet::new())).collect();
        let mut expected_events: HashMap<(u32, u32), Vec<bool>> = HashMap::new();
        for step in 0..TICKS {
            let tick = T0 + step * 40;
            let mut reset: HashSet<u32> = HashSet::new();
            for _ in 0..4 {
                let id = ids[rng.next(CHARS) as usize];
                let (x, y) = (coord(&mut rng), coord(&mut rng));
                request_walk(&world, id, tick, x, y);
            }
            if rng.next(10) < 3 {
                let id = ids[rng.next(CHARS) as usize];
                world.ctx.server.add_to_next_tick(GameEvent::CharacterClearFov(id));
                reset.insert(id);
            }
            if rng.next(100) < 6 {
                let id = ids[rng.next(CHARS) as usize];
                let (x, y) = (coord(&mut rng), coord(&mut rng));
                let (item, from_other) = with(&world, id, |c| (c.to_map_item(), c.current_map_name() == OTHER_MAP));
                let (from, to, to_name) = if from_other {
                    (&other, &world.instance, "Prontera")
                } else {
                    (&world.instance, &other, OTHER_MAP)
                };
                from.state_mut().remove_item(item);
                to.state_mut().insert_item(item);
                with(&world, id, |c| {
                    c.clear_movement();
                    c.set_current_map(to_name.to_string(), 0);
                    c.update_position(x, y);
                    c.clear_map_view();
                });
                from.publish_view();
                to.publish_view();
                reset.insert(id);
            }
            if step == TICKS / 2 {
                world.instance.state_mut().remove_dropped_item(81_000);
                world.instance.publish_view();
                statics.retain(|s| s.id != 81_000);
            }
            for half in 0..2 {
                let sub_tick = tick + half * 20;
                if half == 0 {
                    game_tick(&world, sub_tick);
                    check_tick(&world, &ids, &statics, fov, &reset, &mut previous, &mut expected_events);
                }
                move_tick(&world, sub_tick);
            }
        }

        let actual = events_by_viewer(&world);
        let keys: HashSet<_> = actual.keys().chain(expected_events.keys()).collect();
        for key in keys {
            assert_eq!(actual.get(key), expected_events.get(key), "viewer {} item {}", key.0, key.1);
        }
    }

    fn check_tick(
        world: &World,
        ids: &[u32],
        statics: &[Static],
        fov: i32,
        reset: &HashSet<u32>,
        previous: &mut HashMap<u32, HashSet<u32>>,
        expected_events: &mut HashMap<(u32, u32), Vec<bool>>,
    ) {
        let mut placed: Vec<(u32, String, u16, u16)> = statics.iter().map(|s| (s.id, s.map.to_string(), s.x, s.y)).collect();
        for id in ids {
            with(world, *id, |c| {
                placed.push((*id, c.current_map_name().trim_end_matches(".gat").to_string(), c.x(), c.y()))
            });
        }
        for id in ids {
            let (map, x, y) = with(world, *id, |c| {
                (c.current_map_name().trim_end_matches(".gat").to_string(), c.x(), c.y())
            });
            let now: HashSet<u32> = placed
                .iter()
                .filter(|(other_id, other_map, ox, oy)| {
                    other_id != id && *other_map == map && (*ox as i32 - x as i32).abs() + (*oy as i32 - y as i32).abs() <= fov
                })
                .map(|(other_id, ..)| *other_id)
                .collect();
            let actual: HashSet<u32> = with(world, *id, |c| c.map_view.iter().map(|item| item.id()).collect());
            assert_eq!(actual, now, "map_view of {id} diverged from brute force");
            let before = if reset.contains(id) {
                HashSet::new()
            } else {
                previous.get(id).cloned().unwrap_or_default()
            };
            for gid in now.difference(&before) {
                expected_events.entry((*id, *gid)).or_default().push(true);
            }
            for gid in before.difference(&now) {
                let still_resolvable = ids.contains(gid) || statics.iter().any(|s| s.id == *gid && s.map == map);
                if still_resolvable {
                    expected_events.entry((*id, *gid)).or_default().push(false);
                }
            }
            previous.insert(*id, now);
        }
    }
}

#[test]
fn square_query_matches_brute_force() {
    let mut rng = Lcg(0xA5A5);
    let items = random_items(&mut rng, 400);
    for cell in [1, 7, 20] {
        let grid = grid_of(&items, cell);
        for (x, y, radius) in [
            (0, 0, 2),
            (1, 98, 2),
            (99, 99, 3),
            (50, 50, 2),
            (19, 20, 2),
            (21, 40, 5),
            (60, 1, 0),
        ] {
            let mut found = HashSet::new();
            grid.for_each_in_square(x, y, radius, |item, _| {
                assert!(found.insert(item.id()), "item {} visited twice", item.id());
            });
            let expected: HashSet<u32> = items
                .iter()
                .filter(|(_, position)| (position.x as i32 - x as i32).abs().max((position.y as i32 - y as i32).abs()) <= radius as i32)
                .map(|(item, _)| item.id())
                .collect();
            assert_eq!(found, expected, "cell {cell} center ({x}, {y}) radius {radius}");
        }
    }
}
