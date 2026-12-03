#![allow(dead_code)]
use std::sync::Arc;

use crate::server::model::events::client_notification::Notification;
use crate::server::model::events::game_event::GameEvent;
use crate::server::model::events::persistence_event::PersistenceEvent;
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::map_instance_service::MapInstanceService;
use crate::server::service::mob_service::MobService;
use crate::tests::common;
use crate::tests::common::sync_helper::CountDownLatch;
use crate::tests::common::{TestContext, create_mpsc};

struct MapInstanceServiceTestContext {
    test_context: TestContext,
    map_instance_service: MapInstanceService,
    server_task_queue: Arc<TasksQueue<GameEvent>>,
}

fn before_each() -> MapInstanceServiceTestContext {
    before_each_with_latch(0)
}

fn before_each_with_latch(latch_size: usize) -> MapInstanceServiceTestContext {
    common::before_all();
    let (client_notification_sender, client_notification_receiver) = create_mpsc::<Notification>();
    let (persistence_event_sender, persistence_event_receiver) = create_mpsc::<PersistenceEvent>();
    let mob_service = MobService::new(client_notification_sender.clone(), GlobalConfigService::instance());
    let server_task_queue = Arc::new(TasksQueue::new());
    let count_down_latch = CountDownLatch::new(latch_size);
    MapInstanceServiceTestContext {
        test_context: TestContext::new(
            client_notification_sender.clone(),
            client_notification_receiver,
            persistence_event_sender,
            persistence_event_receiver,
            count_down_latch,
        ),
        server_task_queue: server_task_queue.clone(),
        map_instance_service: MapInstanceService::new(
            client_notification_sender,
            GlobalConfigService::instance(),
            mob_service,
            server_task_queue,
        ),
    }
}

#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod tests {
    use std::collections::HashMap;
    use std::mem;
    use std::sync::Arc;

    use models::enums::element::Element;
    use models::item::DroppedItem;
    use movement::position::Position;
    use packets::packets::PacketZcItemDisappear;

    use crate::server::map_instance_loop::MAP_LOOP_TICK_RATE;
    use crate::server::model::action::Damage;
    use crate::server::model::events::game_event::{CharacterKillMonster, GameEvent};
    use crate::server::model::events::map_event::{MapEvent, MobDropItems, MobLocation};
    use crate::server::model::map_item::{MapItem, MapItemType};
    use crate::server::model::tasks_queue::TasksQueue;
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::tests::common::assert_helper::{
        NotificationExpectation, SentPacket, has_sent_notification, task_queue_contains_event_at_tick,
    };
    use crate::tests::common::map_instance_helper::create_empty_map_instance_state;
    use crate::tests::common::mob_helper::create_mob;
    use crate::tests::common::sync_helper::LATCH_TIMEOUT;
    use crate::tests::map_instance_service_test::before_each;
    use crate::util::tick::{delayed_tick, get_tick};
    use crate::{assert_eq_with_variance, assert_sent_packet_in_current_packetver, assert_task_queue_contains_event_at_tick};

    #[test]
    fn test_mob_die_should_remove_map_item_from_map_instance_and_mob() {
        // Given
        let context = before_each();
        let mut map_instance_state = create_empty_map_instance_state();
        let mob_item_id = 82322;
        let mut mob = create_mob(mob_item_id, "PORING");
        mob.status.set_hp(0);
        map_instance_state.insert_item(MapItem::new(mob_item_id, mob.mob_id, MapItemType::Mob));
        map_instance_state.mobs_mut().insert(mob_item_id, mob);
        // When
        context.map_instance_service.mob_die(&mut map_instance_state, mob_item_id, 0);
        assert!(!map_instance_state.get_mob(mob_item_id).unwrap().is_present());
        context.map_instance_service.remove_dead_mobs(&mut map_instance_state);
        // Then
        assert_eq!(
            mem::discriminant(&map_instance_state.get_mob(mob_item_id)),
            mem::discriminant(&None)
        );
        assert_eq!(
            mem::discriminant(&map_instance_state.get_map_item(mob_item_id)),
            mem::discriminant(&None)
        );
    }

    #[test]
    fn test_mob_die_should_emit_an_event_with_attacker_with_higher_damage_and_mob_id() {
        // Given
        let context = before_each();
        let mut map_instance_state = create_empty_map_instance_state();
        let mob_item_id = 82322;
        let mut mob = create_mob(mob_item_id, "PORING");
        let mob_id = mob.mob_id;
        let x = mob.x;
        let y = mob.y;
        let mob_model = GlobalConfigService::instance().get_mob_by_name("PORING");
        mob.add_attack(150000, 20);
        mob.add_attack(150001, 40);
        mob.add_attack(150000, 30);
        map_instance_state.insert_item(MapItem::new(mob_item_id, mob_id, MapItemType::Mob));
        map_instance_state.mobs_mut().insert(mob_item_id, mob);
        // When
        context.map_instance_service.mob_die(&mut map_instance_state, mob_item_id, 0);
        // Then
        task_queue_contains_event_at_tick(
            context.server_task_queue.clone(),
            GameEvent::CharacterKillMonster(CharacterKillMonster {
                char_id: 150000,
                mob_id,
                mob_x: x,
                mob_y: y,
                map_instance_key: map_instance_state.key().clone(),
                mob_base_exp: mob_model.exp as u32,
                mob_job_exp: mob_model.job_exp as u32,
            }),
            0,
        );
    }

    #[test]
    fn test_mob_drop_item_when_mob_is_a_normal_monster() {
        // Given
        let context = before_each();
        let mut map_instance_state = create_empty_map_instance_state();
        let poring = GlobalConfigService::instance().get_mob_by_name("PORING");
        let mob_drop_items = MobDropItems {
            owner_id: 150000,
            mob_id: poring.id as i16,
            mob_x: 10,
            mob_y: 10,
        };
        let mut expected_dropped_item_amount: HashMap<u32, (String, u32)> = Default::default();
        poring.drops.iter().for_each(|drop_config| {
            // Sometime mob like "PORING" drop an item twice (like "apple") with different
            // drop rates
            let item_drop_amount_expectation = expected_dropped_item_amount
                .entry(GlobalConfigService::instance().get_item_id_from_name(drop_config.item_name.as_str()))
                .or_insert((drop_config.item_name.clone(), 0));
            item_drop_amount_expectation.1 += drop_config.rate as u32; // we use drop rate from configuration as we will iterate 10000 times, drop rate == expected amount of item dropped after 10000 mob killed
        });

        let iterations = 1100; // we need at least 1k iteration to have good statistics
        // When
        let mut drops_per_item: HashMap<u32, u32> = HashMap::new();
        for _ in 0..=iterations {
            for _ in 0..10000 {
                // killing 10k poring
                let drops = context.map_instance_service.mob_drop_items(&mut map_instance_state, mob_drop_items);
                for drop in drops {
                    let item_drop_count = drops_per_item.entry(drop.item_id as u32).or_insert(0);
                    *item_drop_count += 1;
                }
            }
        }
        // Then
        for (item_id, (item_name, expected_drop_amount)) in expected_dropped_item_amount {
            let total_amount_dropped = drops_per_item.get(&item_id).unwrap();
            let average = (*total_amount_dropped as f32 / iterations as f32).round() as u32;
            assert_eq_with_variance!(
                2,
                average,
                expected_drop_amount,
                "Expected item {} to be dropped {} times but was dropped {} times",
                item_name,
                expected_drop_amount,
                average
            );
        }
    }

    #[test]
    fn test_mob_drop_items_should_add_item_to_map_items() {
        // Given
        let context = before_each();
        let poring = GlobalConfigService::instance().get_mob_by_name("PORING");
        let mut map_instance_state = create_empty_map_instance_state();
        let mob_drop_items = MobDropItems {
            owner_id: 150000,
            mob_id: poring.id as i16,
            mob_x: 10,
            mob_y: 10,
        };
        // When
        let drops = context.map_instance_service.mob_drop_items(&mut map_instance_state, mob_drop_items);
        // Then
        for drop in drops {
            assert!(map_instance_state.get_map_item(drop.map_item_id).is_some());
            assert!(matches!(
                map_instance_state.get_map_item(drop.map_item_id).unwrap().object_type(),
                MapItemType::DroppedItem
            ));
            assert!(map_instance_state.get_dropped_item(drop.map_item_id).is_some());
        }
    }

    #[test]
    fn test_mob_being_attacked_should_damage_mob() {
        // Given
        let context = before_each();
        let mut map_instance_state = create_empty_map_instance_state();
        let mob_item_id = 82322;
        let map_instance_tasks_queue = Arc::new(<TasksQueue<MapEvent>>::new());
        let mob = create_mob(mob_item_id, "PORING");
        let max_hp = mob.status.max_hp();
        map_instance_state.insert_item(MapItem::new(mob_item_id, mob.mob_id, MapItemType::Mob));
        map_instance_state.mobs_mut().insert(mob_item_id, mob);
        // When
        context.map_instance_service.mob_being_attacked(
            &mut map_instance_state,
            Damage {
                target_id: mob_item_id,
                attacker_id: 150000,
                damage: 10,
                attacked_at: get_tick(),
                damage_motion: 480,
                element: Element::Neutral,
            },
            map_instance_tasks_queue,
            get_tick(),
        );
        // Then
        assert_eq!(map_instance_state.get_mob(mob_item_id).unwrap().hp(), max_hp - 10);
    }

    #[test]
    fn test_mob_being_attacked_should_trigger_mob_die_when_mob_has_get_more_damage_than_its_hp() {
        // Given
        let context = before_each();
        let mut map_instance_state = create_empty_map_instance_state();
        let mob_item_id = 82322;
        let map_instance_tasks_queue = Arc::new(<TasksQueue<MapEvent>>::new());
        let mob = create_mob(mob_item_id, "PORING");
        let max_hp = mob.status.max_hp();
        map_instance_state.insert_item(MapItem::new(mob_item_id, mob.mob_id, MapItemType::Mob));
        map_instance_state.mobs_mut().insert(mob_item_id, mob);
        // When
        context.map_instance_service.mob_being_attacked(
            &mut map_instance_state,
            Damage {
                target_id: mob_item_id,
                attacker_id: 150000,
                damage: max_hp + 10,
                attacked_at: get_tick(),
                damage_motion: 480,
                element: Element::Neutral,
            },
            map_instance_tasks_queue,
            get_tick(),
        );
        context.map_instance_service.remove_dead_mobs(&mut map_instance_state);
        // Then
        assert!(map_instance_state.get_mob(mob_item_id).is_none());
    }

    #[test]
    fn test_mob_being_attacked_should_delay_mob_vanish_client_side_notification() {
        // Given
        let context = before_each();
        let mut map_instance_state = create_empty_map_instance_state();
        let mob_item_id = 82322;
        let map_instance_tasks_queue = Arc::new(<TasksQueue<MapEvent>>::new());
        let mob = create_mob(mob_item_id, "PORING");
        let original_mob = mob.clone();
        let max_hp = mob.status.max_hp();
        map_instance_state.insert_item(MapItem::new(mob_item_id, mob.mob_id, MapItemType::Mob));
        map_instance_state.mobs_mut().insert(mob_item_id, mob);
        // When
        context.map_instance_service.mob_being_attacked(
            &mut map_instance_state,
            Damage {
                target_id: mob_item_id,
                attacker_id: 150000,
                damage: max_hp + 10,
                attacked_at: get_tick() + 10,
                damage_motion: 480,
                element: Element::Neutral,
            },
            map_instance_tasks_queue.clone(),
            get_tick(),
        );
        // Then
        assert_task_queue_contains_event_at_tick!(
            map_instance_tasks_queue,
            MapEvent::MobDeathClientNotification(MobLocation {
                mob_id: original_mob.id,
                x: original_mob.x,
                y: original_mob.y
            }),
            delayed_tick(10, MAP_LOOP_TICK_RATE)
        );
    }

    #[test]
    fn test_remove_dropped_item_from_map_should_trigger_server_map_item_remove() {
        // Given
        let context = before_each();
        let mut map_instance_state = create_empty_map_instance_state();
        let clover = DroppedItem {
            map_item_id: 1000,
            item_id: GlobalConfigService::instance().get_item_id_from_name("Clover") as i32,
            location: Position { x: 50, y: 50, dir: 0 },
            sub_location: Position { x: 3, y: 3, dir: 0 },
            owner_id: None,
            dropped_at: 0,
            amount: 2,
            is_identified: true,
        };
        map_instance_state.insert_dropped_item(clover);
        // When
        context
            .map_instance_service
            .remove_dropped_item_from_map(&mut map_instance_state, clover.map_item_id);
        context.map_instance_service.notify_item_removed(clover.map_item_id);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, LATCH_TIMEOUT);
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_fov(
                50,
                50,
                vec![SentPacket::with_id(PacketZcItemDisappear::packet_id(
                    GlobalConfigService::instance().packetver()
                ))]
            )
        );
        assert_task_queue_contains_event_at_tick!(
            context.server_task_queue.clone(),
            GameEvent::MapNotifyItemRemoved(clover.map_item_id),
            0
        );
    }
}

#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod mobs_movement_tests {
    use movement::path::PathNode;

    use crate::server::model::movement::{Movable, Movement};
    use crate::server::state::map_instance::{MapInstanceState, MobSpawnTrack};
    use crate::server::state::mob::Mob;
    use crate::tests::common::map_instance_helper::create_empty_map_instance_state;
    use crate::tests::common::mob_helper::create_mob;
    use crate::tests::map_instance_service_test::before_each;

    const T: u128 = 1_000_000;
    const SPEED: u16 = 150;
    const MOB_A: u32 = 82001;
    const MOB_B: u32 = 82002;
    const MOB_C: u32 = 82003;

    fn mob_at(id: u32, x: u16, y: u16) -> Mob {
        let mut mob = create_mob(id, "PORING");
        mob.x = x;
        mob.y = y;
        mob.status.set_speed(SPEED);
        mob
    }

    // Movements are stored as a stack: the next step is the last element.
    fn straight_path(cells: &[(u16, u16)], move_at: u128) -> Vec<Movement> {
        cells.iter().rev().map(|(x, y)| Movement::new(*x, *y, move_at)).collect()
    }

    fn moving_mob(id: u32, x: u16, y: u16, cells: &[(u16, u16)], move_at: u128) -> Mob {
        let mut mob = mob_at(id, x, y);
        mob.movements = straight_path(cells, move_at);
        assert!(mob.transition_to_moving());
        mob
    }

    fn path_node(x: u16, y: u16, is_diagonal: bool) -> PathNode {
        PathNode {
            id: 0,
            parent_id: 0,
            x,
            y,
            g_cost: 0,
            f_cost: 0,
            is_open: false,
            is_diagonal,
        }
    }

    fn state_with(mobs: Vec<Mob>) -> MapInstanceState {
        let mut state = create_empty_map_instance_state();
        mobs.into_iter().for_each(|mob| state.insert_mob(mob));
        state
    }

    fn cell_of(state: &MapInstanceState, id: u32) -> (u16, u16) {
        let mob = state.get_mob(id).unwrap();
        (mob.x, mob.y)
    }

    #[test]
    fn s2_mob_moves_one_cell_per_movement_delay() {
        // Given
        let context = before_each();
        let mut state = state_with(vec![moving_mob(MOB_A, 10, 10, &[(11, 10), (12, 10), (13, 10)], T)]);
        // When
        context.map_instance_service.mobs_movement(&mut state, T - 1);
        // Then
        assert_eq!(cell_of(&state, MOB_A), (10, 10));
        assert_eq!(state.get_mob(MOB_A).unwrap().movements().len(), 3);
        // When
        context.map_instance_service.mobs_movement(&mut state, T);
        // Then
        assert_eq!(cell_of(&state, MOB_A), (11, 10));
        let mob = state.get_mob(MOB_A).unwrap();
        assert_eq!(mob.last_moved_at, T);
        assert_eq!(mob.peek_movement().unwrap().move_at(), T + 150);
        // When
        context.map_instance_service.mobs_movement(&mut state, T + 149);
        // Then
        assert_eq!(cell_of(&state, MOB_A), (11, 10));
        // When
        context.map_instance_service.mobs_movement(&mut state, T + 150);
        // Then
        assert_eq!(cell_of(&state, MOB_A), (12, 10));
    }

    #[test]
    fn s3_diagonal_step_uses_diagonal_delay() {
        // Given
        let context = before_each();
        let mut mob = mob_at(MOB_A, 90, 90);
        mob.movements = Movement::from_path(vec![path_node(91, 90, false), path_node(92, 91, true)], T);
        assert!(mob.transition_to_moving());
        let mut state = state_with(vec![mob]);
        // When
        context.map_instance_service.mobs_movement(&mut state, T);
        // Then
        assert_eq!(cell_of(&state, MOB_A), (91, 90));
        assert_eq!(state.get_mob(MOB_A).unwrap().peek_movement().unwrap().move_at(), T + 214);
    }

    #[test]
    fn s4_mob_becomes_idle_when_path_is_complete() {
        // Given
        let context = before_each();
        let mut state = state_with(vec![moving_mob(MOB_A, 10, 10, &[(11, 10)], T)]);
        // When
        context.map_instance_service.mobs_movement(&mut state, T);
        // Then
        assert_eq!(cell_of(&state, MOB_A), (11, 10));
        let mob = state.get_mob(MOB_A).unwrap();
        assert!(!mob.is_moving());
        assert!(mob.is_idle());
    }

    #[test]
    fn s5_dead_mob_is_removed_before_movement() {
        // Given
        let context = before_each();
        let mut dead = moving_mob(MOB_A, 10, 10, &[(11, 10)], T);
        dead.set_to_remove();
        let mut state = state_with(vec![dead, moving_mob(MOB_B, 20, 20, &[(21, 20), (22, 20)], T)]);
        let mut spawn_track = MobSpawnTrack::default(0);
        spawn_track.increment_spawn();
        state.mob_spawns_tracks_mut().insert(0, spawn_track);
        // When
        context.map_instance_service.mobs_movement(&mut state, T);
        // Then
        assert!(state.get_mob(MOB_A).is_none());
        assert!(state.get_map_item(MOB_A).is_none());
        assert_eq!(cell_of(&state, MOB_B), (21, 20));
        assert_eq!(state.mob_spawns_tracks().get(&0).unwrap().spawned_amount, 1);
    }

    #[test]
    fn s6_flinch_blocks_movement_until_boundary_tick() {
        // Given
        let context = before_each();
        let mut mob = mob_at(MOB_A, 10, 10);
        mob.transition_to_flinching(T);
        let until = T + mob.damage_motion as u128;
        mob.movements = straight_path(&[(11, 10), (12, 10)], T);
        let mut state = state_with(vec![mob]);
        // When
        context.map_instance_service.mobs_movement(&mut state, until - 1);
        // Then
        assert_eq!(cell_of(&state, MOB_A), (10, 10));
        let mob = state.get_mob(MOB_A).unwrap();
        assert_eq!(mob.movements().len(), 2);
        assert!(mob.is_flinching());
        // When
        context.map_instance_service.mobs_movement(&mut state, until);
        // Then
        assert_eq!(cell_of(&state, MOB_A), (11, 10));
        assert!(!state.get_mob(MOB_A).unwrap().is_flinching());
    }

    #[test]
    fn s7_mobs_movement_ignores_pause_flag() {
        // Given
        let context = before_each();
        let mut state = state_with(vec![moving_mob(MOB_A, 10, 10, &[(11, 10), (12, 10)], T)]);
        state.set_mob_movement_paused(true);
        // When
        context.map_instance_service.mobs_movement(&mut state, T);
        // Then
        assert_eq!(cell_of(&state, MOB_A), (11, 10));
    }

    #[test]
    fn s8_idle_or_not_yet_due_mobs_are_untouched() {
        // Given
        let context = before_each();
        let mut state = state_with(vec![mob_at(MOB_A, 10, 10), moving_mob(MOB_B, 20, 20, &[(21, 20)], T + 1)]);
        // When
        context.map_instance_service.mobs_movement(&mut state, T);
        // Then
        assert_eq!(cell_of(&state, MOB_A), (10, 10));
        assert_eq!(cell_of(&state, MOB_B), (20, 20));
        let idle = state.get_mob(MOB_A).unwrap();
        assert!(idle.is_idle());
        assert_eq!(idle.last_moved_at, 0);
        let waiting = state.get_mob(MOB_B).unwrap();
        assert!(!waiting.is_idle());
        assert_eq!(waiting.movements().len(), 1);
        assert_eq!(waiting.last_moved_at, 0);
    }

    #[test]
    fn s11_empty_state_does_not_panic() {
        // Given
        let context = before_each();
        let mut state = create_empty_map_instance_state();
        // When
        context.map_instance_service.mobs_movement(&mut state, T);
        // Then
        assert!(state.mobs().is_empty());
    }

    #[test]
    fn s12_all_dead_mobs_are_removed() {
        // Given
        let context = before_each();
        let mobs = [MOB_A, MOB_B, MOB_C]
            .into_iter()
            .map(|id| {
                let mut mob = moving_mob(id, 10, 10, &[(11, 10)], T);
                mob.set_to_remove();
                mob
            })
            .collect();
        let mut state = state_with(mobs);
        // When
        context.map_instance_service.mobs_movement(&mut state, T);
        // Then
        assert!(state.mobs().is_empty());
        for id in [MOB_A, MOB_B, MOB_C] {
            assert!(state.get_map_item(id).is_none());
        }
    }
}
