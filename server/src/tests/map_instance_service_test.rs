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

pub struct MapInstanceServiceTestContext {
    test_context: TestContext,
    pub map_instance_service: MapInstanceService,
    server_task_queue: Arc<TasksQueue<GameEvent>>,
}

pub fn before_each() -> MapInstanceServiceTestContext {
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
    use std::time::Duration;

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
    use crate::server::service::map_instance_service::{clamp_mob_level, mob_status_packet};
    use crate::server::state::mob::Mob;
    use crate::tests::common::assert_helper::{
        NotificationExpectation, SentPacket, has_sent_notification, task_queue_contains_event_at_tick,
    };
    use crate::tests::common::map_instance_helper::create_empty_map_instance_state;
    use crate::tests::common::mob_helper::create_mob;
    use crate::tests::map_instance_service_test::before_each;
    use crate::util::tick::{delayed_tick, get_tick};
    use crate::{assert_sent_packet_in_current_packetver, assert_task_queue_contains_event_at_tick};

    #[test]
    fn test_mob_die_should_remove_map_item_from_map_instance_and_mob() {
        // Given
        let context = before_each();
        let mut map_instance_state = create_empty_map_instance_state();
        let mob_item_id = 82322;
        let mut mob = create_mob(mob_item_id, "PORING");
        mob.status_mut().set_hp(0);
        map_instance_state.insert_item(MapItem::new(mob_item_id, mob.mob_id, MapItemType::Mob));
        map_instance_state.mobs_mut().insert(mob_item_id, mob);
        // When
        context.map_instance_service.mob_die(&mut map_instance_state, mob_item_id, 0, 0);
        assert_eq!(map_instance_state.get_mob(mob_item_id).unwrap().is_present(), false);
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
        context.map_instance_service.mob_die(&mut map_instance_state, mob_item_id, 0, 0);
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
        const KILLS: u32 = 500_000;
        let context = before_each();
        let mut map_instance_state = create_empty_map_instance_state();
        let poring = GlobalConfigService::instance().get_mob_by_name("PORING");
        let mob_drop_items = MobDropItems {
            owner_id: 150000,
            mob_id: poring.id as i16,
            mob_x: 10,
            mob_y: 10,
        };
        let game_config = &GlobalConfigService::instance().config().game;
        // item_id -> (name, expected drops, variance); PORING drops "apple" twice with different rates
        let mut expectations: HashMap<i32, (String, f64, f64)> = HashMap::new();
        for drop in poring.drops.iter() {
            let rate_multiplier = if drop.is_card {
                game_config.drop_rate_card
            } else {
                game_config.drop_rate
            };
            let effective_rate = (drop.rate as f32 * rate_multiplier).round() as u32;
            let p = effective_rate.min(10000) as f64 / 10000.0;
            let entry = expectations.entry(drop.item_id).or_insert((drop.item_name.clone(), 0.0, 0.0));
            entry.1 += KILLS as f64 * p;
            entry.2 += KILLS as f64 * p * (1.0 - p);
        }

        // When
        let mut drops_per_item: HashMap<i32, u32> = HashMap::new();
        for _ in 0..KILLS {
            for drop in context.map_instance_service.mob_drop_items(&mut map_instance_state, mob_drop_items) {
                *drops_per_item.entry(drop.item_id).or_insert(0) += 1;
            }
        }

        // Then
        for (item_id, (item_name, expected, variance)) in expectations.iter() {
            let observed = drops_per_item.get(item_id).copied().unwrap_or(0) as f64;
            let sigma = variance.sqrt();
            assert!(
                (observed - expected).abs() <= 5.0 * sigma + 1.0,
                "Item {} dropped {} times, expected {:.1} (sigma {:.1})",
                item_name,
                observed,
                expected,
                sigma
            );
            if *expected > 0.0 {
                assert!(observed > 0.0, "Item {} never dropped, expected {:.1}", item_name, expected);
            } else {
                assert_eq!(observed, 0.0, "Item {} dropped but its rate is 0", item_name);
            }
        }
        for item_id in drops_per_item.keys() {
            assert!(
                expectations.contains_key(item_id),
                "Unexpected item {} dropped by PORING",
                item_id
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

    fn sent_mob_statuses(context: &super::MapInstanceServiceTestContext) -> Vec<(u16, u16, packets::packets::PacketZcMobStatus)> {
        let notifications = context.test_context.received_notification().lock().unwrap().clone();
        notifications
            .iter()
            .filter_map(|notification| match notification {
                crate::server::model::events::client_notification::Notification::Area(area) => {
                    let packet = packets::parse_server_packet(area.serialized_packet()).unwrap();
                    let status = packet.as_any().downcast_ref::<packets::packets::PacketZcMobStatus>()?.clone();
                    match area.range_type {
                        crate::server::model::events::client_notification::AreaNotificationRangeType::Fov { x, y, .. } => {
                            Some((x, y, status))
                        }
                        _ => None,
                    }
                }
                _ => None,
            })
            .collect()
    }

    fn attack_mob_with_damage(damage: u32, present: bool, known: bool) -> (super::MapInstanceServiceTestContext, Mob) {
        let context = super::before_each_with_latch(0);
        let mut map_instance_state = create_empty_map_instance_state();
        let mob_item_id = 82322;
        let mut mob = create_mob(mob_item_id, "PORING");
        mob.status_mut().set_max_hp(1000);
        mob.status_mut().set_hp(1000);
        let expected_mob = mob.clone();
        if !present {
            mob.set_to_remove();
        }
        if known {
            map_instance_state.insert_item(MapItem::new(mob_item_id, mob.mob_id, MapItemType::Mob));
            map_instance_state.mobs_mut().insert(mob_item_id, mob);
        }
        context.map_instance_service.mob_being_attacked(
            &mut map_instance_state,
            Damage {
                target_id: mob_item_id,
                attacker_id: 150000,
                damage,
                attacked_at: get_tick(),
                damage_motion: 480,
            },
            Arc::new(<TasksQueue<MapEvent>>::new()),
            get_tick(),
        );
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(100));
        (context, expected_mob)
    }

    #[test]
    fn mob_status_packet_from_mob() {
        let _context = before_each();
        let mut mob = create_mob(82322, "PORING");
        mob.status_mut().set_hp(1234);
        mob.status_mut().set_max_hp(5000);

        let packet = mob_status_packet(&mob, 12);

        assert_eq!(packet.gid, 82322);
        assert_eq!(packet.level, 12);
        assert_eq!(packet.hp, 1234);
        assert_eq!(packet.max_hp, 5000);
        assert_eq!(packet.raw.len(), 16);
    }

    #[test]
    fn mob_status_packet_clamps_level() {
        assert_eq!(clamp_mob_level(i32::MAX), i16::MAX);
        assert_eq!(clamp_mob_level(12), 12);
        assert_eq!(clamp_mob_level(-5), 0);
    }

    #[test]
    fn mob_status_broadcast_after_damage() {
        let (context, mob) = attack_mob_with_damage(300, true, true);

        let sent = sent_mob_statuses(&context);

        assert_eq!(sent.len(), 1);
        let (x, y, packet) = &sent[0];
        assert_eq!((*x, *y), (mob.x, mob.y));
        assert_eq!(packet.gid, mob.id);
        assert_eq!(packet.hp, 700);
        assert_eq!(packet.max_hp, 1000);
        assert_eq!(
            packet.level as i32,
            GlobalConfigService::instance().get_mob(mob.mob_id as i32).level
        );
    }

    #[test]
    fn mob_status_broadcast_on_lethal_damage() {
        let (context, _) = attack_mob_with_damage(5000, true, true);

        let sent = sent_mob_statuses(&context);

        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].2.hp, 0);
    }

    #[test]
    fn mob_status_no_broadcast_on_zero_damage() {
        let (context, _) = attack_mob_with_damage(0, true, true);

        assert!(sent_mob_statuses(&context).is_empty());
    }

    #[test]
    fn mob_status_no_broadcast_for_missing_mob() {
        let (absent, _) = attack_mob_with_damage(300, true, false);
        let (removed, _) = attack_mob_with_damage(300, false, true);

        assert!(sent_mob_statuses(&absent).is_empty());
        assert!(sent_mob_statuses(&removed).is_empty());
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
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_fov(50, 50, vec![SentPacket::with_id(PacketZcItemDisappear::PACKET_ID)])
        );
        assert!(
            context.server_task_queue.is_empty(),
            "removal must not be notified before the view is published"
        );
        context
            .map_instance_service
            .flush_removed_item_notifications(&mut map_instance_state);
        assert_task_queue_contains_event_at_tick!(
            context.server_task_queue.clone(),
            GameEvent::MapNotifyItemRemoved(clover.map_item_id),
            0
        );
    }

    #[test]
    fn remove_dropped_item_should_notify_game_loop_only_after_flush() {
        // Given
        let context = before_each();
        let mut map_instance_state = create_empty_map_instance_state();
        let item_id = 1000;
        map_instance_state.insert_dropped_item(DroppedItem {
            map_item_id: item_id,
            item_id: GlobalConfigService::instance().get_item_id_from_name("Clover") as i32,
            location: Position { x: 50, y: 50, dir: 0 },
            sub_location: Position { x: 3, y: 3, dir: 0 },
            owner_id: None,
            dropped_at: 0,
            amount: 2,
            is_identified: true,
        });
        // When
        context
            .map_instance_service
            .remove_dropped_item_from_map(&mut map_instance_state, item_id);
        // Then
        assert!(context.server_task_queue.is_empty());
        context
            .map_instance_service
            .flush_removed_item_notifications(&mut map_instance_state);
        assert_task_queue_contains_event_at_tick!(context.server_task_queue.clone(), GameEvent::MapNotifyItemRemoved(item_id), 0);
        context
            .map_instance_service
            .flush_removed_item_notifications(&mut map_instance_state);
        assert!(
            context.server_task_queue.is_empty(),
            "a flushed notification must not be sent twice"
        );
    }
}

#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod act_start_time_tests {
    use std::time::Duration;

    use packets::packets::PacketZcNotifyAct;

    use crate::server::model::events::game_event::GameEvent;
    use crate::server::model::events::map_event::MobAttackCharacter;
    use crate::tests::common::map_instance_helper::create_empty_map_instance_state;
    use crate::tests::map_instance_service_test::before_each;
    use crate::util::tick::{get_tick, get_tick_client};

    #[test]
    fn test_mob_attack_notify_act_should_carry_start_time() {
        // Given
        let context = before_each();
        let map_instance_state = create_empty_map_instance_state();
        let char_id = 150000;
        let mob_id = 82322;
        let tick_before_call = get_tick_client();
        // When
        context.map_instance_service.mob_attack_character(
            &map_instance_state,
            MobAttackCharacter {
                mob_id,
                target_char_id: char_id,
                damage: 10,
                attack_motion: 1000,
                mob_x: 50,
                mob_y: 50,
            },
            get_tick(),
        );
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        let packets = context.test_context.get_sent_packet(vec![PacketZcNotifyAct::PACKET_ID]);
        let packet = cast!(packets[0], PacketZcNotifyAct);
        assert_eq!(packet.gid, mob_id);
        assert_eq!(packet.target_gid, char_id);
        assert!(
            packet.start_time >= tick_before_call,
            "start_time {} < {}",
            packet.start_time,
            tick_before_call
        );
    }

    #[test]
    fn test_mob_attack_damage_display_clamped_to_i16() {
        let context = before_each();
        let map_instance_state = create_empty_map_instance_state();
        let char_id = 150000;

        context.map_instance_service.mob_attack_character(
            &map_instance_state,
            MobAttackCharacter {
                mob_id: 82322,
                target_char_id: char_id,
                damage: 40_000,
                attack_motion: 1000,
                mob_x: 50,
                mob_y: 50,
            },
            get_tick(),
        );

        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        let packets = context.test_context.get_sent_packet(vec![PacketZcNotifyAct::PACKET_ID]);
        let packet = cast!(packets[0], PacketZcNotifyAct);
        assert_eq!(packet.damage, i16::MAX);
        let mut real_damages = vec![];
        while let Some(events) = context.server_task_queue.pop() {
            for event in events {
                if let GameEvent::CharacterDamage(damage) = event {
                    real_damages.push(damage.damage);
                }
            }
        }
        assert_eq!(real_damages, vec![40_000]);
    }
}

#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod mob_status_request_tests {
    use std::sync::Arc;
    use std::time::Duration;

    use packets::packets::PacketZcMobStatus;

    use crate::server::game_loop::GAME_TICK_RATE;
    use crate::server::map_instance_loop::MAP_LOOP_TICK_RATE;
    use crate::server::model::action::Damage;
    use crate::server::model::events::client_notification::Notification;
    use crate::server::model::events::game_event::{CharacterKillMonster, GameEvent};
    use crate::server::model::events::map_event::{MapEvent, MobLocation, MobStatusRequest};
    use crate::server::model::map_item::{MapItem, MapItemType};
    use crate::server::model::tasks_queue::TasksQueue;
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::server::service::map_instance_service::clamp_mob_level;
    use crate::server::state::map_instance::MapInstanceState;
    use crate::tests::common::assert_helper::task_queue_contains_event_at_tick;
    use crate::tests::common::map_instance_helper::create_empty_map_instance_state;
    use crate::tests::common::mob_helper::create_mob;
    use crate::tests::map_instance_service_test::{MapInstanceServiceTestContext, before_each};
    use crate::util::tick::{delayed_tick, get_tick};

    const REQUESTER: u32 = 150000;
    const MOB_GID: u32 = 82322;

    fn state_with_mob(hp: u32, max_hp: u32, present: bool) -> MapInstanceState {
        let mut state = create_empty_map_instance_state();
        let mut mob = create_mob(MOB_GID, "PORING");
        mob.status_mut().set_max_hp(max_hp);
        mob.status_mut().set_hp(hp);
        if !present {
            mob.set_to_remove();
        }
        state.insert_item(MapItem::new(MOB_GID, mob.mob_id, MapItemType::Mob));
        state.mobs_mut().insert(MOB_GID, mob);
        state
    }

    fn request_status(context: &MapInstanceServiceTestContext, state: &MapInstanceState, mob_id: u32) -> Vec<Notification> {
        context.map_instance_service.mob_status_request(
            state,
            MobStatusRequest {
                char_id: REQUESTER,
                mob_id,
            },
        );
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(100));
        context.test_context.received_notification().lock().unwrap().clone()
    }

    fn parse_status(notification: &Notification) -> PacketZcMobStatus {
        let Notification::Char(char_notification) = notification else {
            panic!("expected a Char notification, got {notification:?}");
        };
        let packet = packets::parse_server_packet(char_notification.serialized_packet()).unwrap();
        packet
            .as_any()
            .downcast_ref::<PacketZcMobStatus>()
            .expect("expected PacketZcMobStatus")
            .clone()
    }

    #[test]
    fn mob_status_request_sends_status_to_requester() {
        let context = before_each();
        let state = state_with_mob(40, 63, true);

        let notifications = request_status(&context, &state, MOB_GID);

        assert_eq!(notifications.len(), 1);
        let Notification::Char(char_notification) = &notifications[0] else {
            panic!("expected a Char notification");
        };
        assert_eq!(char_notification.char_id(), REQUESTER);
        let status = parse_status(&notifications[0]);
        assert_eq!(status.gid, MOB_GID);
        assert_eq!(status.hp, 40);
        assert_eq!(status.max_hp, 63);
        assert_eq!(
            status.level as i32,
            GlobalConfigService::instance()
                .get_mob(create_mob(MOB_GID, "PORING").mob_id as i32)
                .level
        );
    }

    #[test]
    fn mob_status_request_unknown_mob_sends_nothing() {
        let context = before_each();
        let state = state_with_mob(40, 63, true);

        let notifications = request_status(&context, &state, MOB_GID + 1);

        assert!(notifications.is_empty());
    }

    #[test]
    fn mob_status_request_dead_mob_sends_nothing() {
        let context = before_each();
        let state = state_with_mob(0, 63, false);

        let notifications = request_status(&context, &state, MOB_GID);

        assert!(notifications.is_empty());
    }

    #[test]
    fn mob_status_request_clamps_level() {
        let context = before_each();
        let state = state_with_mob(40, 63, true);
        let configured_level = GlobalConfigService::instance()
            .get_mob(create_mob(MOB_GID, "PORING").mob_id as i32)
            .level;

        let notifications = request_status(&context, &state, MOB_GID);

        assert_eq!(notifications.len(), 1);
        assert_eq!(parse_status(&notifications[0]).level, clamp_mob_level(configured_level));
        assert_eq!(clamp_mob_level(i32::MAX), i16::MAX);
    }

    #[test]
    fn mob_status_request_is_not_broadcast() {
        let context = before_each();
        let state = state_with_mob(40, 63, true);

        let notifications = request_status(&context, &state, MOB_GID);

        assert_eq!(notifications.len(), 1);
        assert!(
            notifications
                .iter()
                .all(|notification| matches!(notification, Notification::Char(_)))
        );
    }

    #[test]
    fn lethal_damage_kill_event_not_before_vanish() {
        let context = before_each();
        let mut state = state_with_mob(63, 63, true);
        let queue = Arc::new(<TasksQueue<MapEvent>>::new());
        let mob = state.get_mob(MOB_GID).unwrap();
        let (mob_x, mob_y, mob_id) = (mob.x, mob.y, mob.mob_id);
        let tick = get_tick();

        context.map_instance_service.mob_being_attacked(
            &mut state,
            Damage {
                target_id: MOB_GID,
                attacker_id: REQUESTER,
                damage: 1000,
                attacked_at: tick + 480,
                damage_motion: 480,
            },
            queue.clone(),
            tick,
        );

        task_queue_contains_event_at_tick(
            queue,
            MapEvent::MobDeathClientNotification(MobLocation {
                mob_id: MOB_GID,
                x: mob_x,
                y: mob_y,
            }),
            delayed_tick(480, MAP_LOOP_TICK_RATE),
        );
        let mob_model = GlobalConfigService::instance().get_mob(mob_id as i32);
        task_queue_contains_event_at_tick(
            context.server_task_queue.clone(),
            GameEvent::CharacterKillMonster(CharacterKillMonster {
                char_id: REQUESTER,
                mob_id,
                mob_x,
                mob_y,
                map_instance_key: state.key().clone(),
                mob_base_exp: mob_model.exp as u32,
                mob_job_exp: mob_model.job_exp as u32,
            }),
            delayed_tick(480, GAME_TICK_RATE),
        );
    }

    #[test]
    fn lethal_damage_with_past_attacked_at_does_not_underflow() {
        let context = before_each();
        let mut state = state_with_mob(63, 63, true);
        let queue = Arc::new(<TasksQueue<MapEvent>>::new());
        let mob = state.get_mob(MOB_GID).unwrap();
        let (mob_x, mob_y, mob_id) = (mob.x, mob.y, mob.mob_id);
        let tick = get_tick();

        context.map_instance_service.mob_being_attacked(
            &mut state,
            Damage {
                target_id: MOB_GID,
                attacker_id: REQUESTER,
                damage: 1000,
                attacked_at: tick - 100,
                damage_motion: 480,
            },
            queue.clone(),
            tick,
        );

        task_queue_contains_event_at_tick(
            queue,
            MapEvent::MobDeathClientNotification(MobLocation {
                mob_id: MOB_GID,
                x: mob_x,
                y: mob_y,
            }),
            delayed_tick(0, MAP_LOOP_TICK_RATE),
        );
        let mob_model = GlobalConfigService::instance().get_mob(mob_id as i32);
        task_queue_contains_event_at_tick(
            context.server_task_queue.clone(),
            GameEvent::CharacterKillMonster(CharacterKillMonster {
                char_id: REQUESTER,
                mob_id,
                mob_x,
                mob_y,
                map_instance_key: state.key().clone(),
                mob_base_exp: mob_model.exp as u32,
                mob_job_exp: mob_model.job_exp as u32,
            }),
            0,
        );
    }
}

#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod mobs_movement_step_tests {
    use std::mem;

    use movement::{Movable, Movement};

    use crate::server::model::map_item::{MapItem, MapItemType};
    use crate::server::state::map_instance::MapInstanceState;
    use crate::tests::common::map_instance_helper::create_empty_map_instance_state;
    use crate::tests::common::mob_helper::create_mob;
    use crate::tests::map_instance_service_test::before_each;
    use crate::util::tick::get_tick;

    const MOB_GID: u32 = 82322;

    fn state_with_moving_mob(movements: Vec<Movement>) -> MapInstanceState {
        let mut state = create_empty_map_instance_state();
        let mut mob = create_mob(MOB_GID, "PORING");
        assert!(mob.transition_to_moving());
        mob.set_movement(movements);
        state.insert_item(MapItem::new(MOB_GID, mob.mob_id, MapItemType::Mob));
        state.mobs_mut().insert(MOB_GID, mob);
        state
    }

    #[test]
    fn mobs_movement_step_moves_due_mob() {
        let context = before_each();
        let tick = get_tick();
        let mut state = state_with_moving_mob(vec![Movement::new(92, 90, tick), Movement::new(91, 90, tick - 5)]);

        context.map_instance_service.mobs_movement_step(&mut state, tick);

        let mob = state.get_mob(MOB_GID).unwrap();
        assert_eq!((mob.x, mob.y), (91, 90));
        assert_eq!(mob.peek_movement().unwrap().position().x, 92);
        assert_eq!(
            mob.peek_movement().unwrap().move_at(),
            tick + Movement::delay(mob.status.speed(), false)
        );
    }

    #[test]
    fn mobs_movement_step_waits_until_move_at() {
        let context = before_each();
        let tick = get_tick();
        let mut state = state_with_moving_mob(vec![Movement::new(91, 90, tick + 500)]);

        context.map_instance_service.mobs_movement_step(&mut state, tick);

        let mob = state.get_mob(MOB_GID).unwrap();
        assert_eq!((mob.x, mob.y), (90, 90));
        assert!(mob.is_moving());
    }

    #[test]
    fn mobs_movement_step_skips_flinching_mob() {
        let context = before_each();
        let tick = get_tick();
        let mut state = state_with_moving_mob(vec![]);
        let mob = state.mobs_mut().get_mut(&MOB_GID).unwrap();
        mob.transition_to_flinching(tick);
        mob.set_movement(vec![Movement::new(91, 90, tick - 5)]);

        context.map_instance_service.mobs_movement_step(&mut state, tick);

        let mob = state.get_mob(MOB_GID).unwrap();
        assert_eq!((mob.x, mob.y), (90, 90));
        assert!(mob.is_flinching());
    }

    #[test]
    fn mobs_movement_step_removes_dead_mobs_first() {
        let context = before_each();
        let mut state = state_with_moving_mob(vec![]);
        let alive_gid = MOB_GID + 1;
        let alive = create_mob(alive_gid, "PORING");
        state.insert_item(MapItem::new(alive_gid, alive.mob_id, MapItemType::Mob));
        state.mobs_mut().insert(alive_gid, alive);
        state.mobs_mut().get_mut(&MOB_GID).unwrap().set_to_remove();

        context.map_instance_service.mobs_movement_step(&mut state, get_tick());

        assert!(state.get_mob(MOB_GID).is_none());
        assert_eq!(mem::discriminant(&state.get_map_item(MOB_GID)), mem::discriminant(&None));
        assert!(state.get_mob(alive_gid).is_some());
        assert!(state.get_map_item(alive_gid).is_some());
    }

    #[test]
    fn mobs_movement_step_completes_movement() {
        let context = before_each();
        let tick = get_tick();
        let mut state = state_with_moving_mob(vec![Movement::new(91, 90, tick - 5)]);

        context.map_instance_service.mobs_movement_step(&mut state, tick);

        let mob = state.get_mob(MOB_GID).unwrap();
        assert!(!mob.is_moving());
        assert!(mob.is_idle());
        assert_eq!((mob.x, mob.y), (91, 90));
    }
}

#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod mob_status_handler_tests {
    use std::sync::Arc;
    use std::time::Duration;

    use crate::server::model::events::map_event::{MapEvent, MobStatusRequest};
    use crate::server::model::tasks_queue::TasksQueue;
    use crate::server::request_handler::action::mob_status::enqueue_mob_status_request;
    use crate::tests::common::assert_helper::task_queue_contains_event;
    use crate::tests::common::character_helper::create_character;
    use crate::tests::common::map_instance_helper::create_named_map_instance;
    use crate::tests::common::server_helper::create_empty_server_state;
    use crate::tests::map_instance_service_test::before_each;

    #[test]
    fn mob_status_handler_enqueues_map_event() {
        let context = before_each();
        let mut server_state = create_empty_server_state();
        let queue = Arc::new(<TasksQueue<MapEvent>>::new());
        let instance = create_named_map_instance("hstatus", context.test_context.client_notification_sender(), queue.clone());
        server_state
            .map_instances_mut()
            .entry("hstatus".to_string())
            .or_default()
            .push(Arc::new(instance));
        let mut character = create_character();
        character.set_current_map("hstatus".to_string(), 0);

        enqueue_mob_status_request(&server_state, &character, 300094);

        task_queue_contains_event(
            queue,
            MapEvent::MobStatusRequest(MobStatusRequest {
                char_id: character.char_id,
                mob_id: 300094,
            }),
        );
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(50));
        assert!(context.test_context.received_notification().lock().unwrap().is_empty());
    }

    #[test]
    fn mob_status_handler_without_map_instance_is_noop() {
        let context = before_each();
        let mut server_state = create_empty_server_state();
        let queue = Arc::new(<TasksQueue<MapEvent>>::new());
        let other_instance = create_named_map_instance("hother", context.test_context.client_notification_sender(), queue.clone());
        server_state
            .map_instances_mut()
            .entry("hother".to_string())
            .or_default()
            .push(Arc::new(other_instance));
        let mut character = create_character();
        character.set_current_map("nowhere".to_string(), 0);

        enqueue_mob_status_request(&server_state, &character, 300094);

        assert!(queue.is_empty());
        assert!(context.test_context.received_notification().lock().unwrap().is_empty());
    }
}

#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod free_cell_around {
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    use models::enums::EnumWithMaskValueU16;
    use models::enums::cell::CellType;

    use crate::server::model::map::Map;
    use crate::util::coordinate;

    const SIZE: u16 = 100;

    fn cells_with(walkable: &[(u16, u16)]) -> Vec<u16> {
        let mut cells = vec![0u16; SIZE as usize * SIZE as usize + 1];
        for (x, y) in walkable {
            cells[coordinate::get_cell_index_of(*x, *y, SIZE)] = CellType::Walkable.as_flag();
        }
        cells
    }

    fn all_walkable() -> Vec<u16> {
        vec![CellType::Walkable.as_flag(); SIZE as usize * SIZE as usize + 1]
    }

    fn find_within_one_second(cells: Vec<u16>, x: u16, y: u16) -> (u16, u16) {
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let mut rng = fastrand::Rng::with_seed(7);
            let _ = sender.send(Map::find_random_free_cell_around(&cells, SIZE, SIZE, x, y, &mut rng));
        });
        receiver
            .recv_timeout(Duration::from_secs(1))
            .expect("find_random_free_cell_around did not return within 1 s")
    }

    #[test]
    fn free_cell_around_returns_when_center_window_unwalkable() {
        assert_eq!(find_within_one_second(cells_with(&[(51, 51)]), 50, 50), (51, 51));
    }

    #[test]
    fn free_cell_around_falls_back_to_nearest_walkable() {
        assert_eq!(find_within_one_second(cells_with(&[(10, 10)]), 50, 50), (10, 10));
    }

    #[test]
    fn free_cell_around_without_walkable_cell_returns_clamped_position() {
        assert_eq!(find_within_one_second(cells_with(&[]), 50, 50), (50, 50));
        assert_eq!(find_within_one_second(cells_with(&[]), 150, 150), (99, 99));
    }

    #[test]
    fn free_cell_around_stays_in_3x3_block_and_bounds() {
        let cells = all_walkable();
        let mut rng = fastrand::Rng::with_seed(11);
        for (x, y) in [(0u16, 0u16), (99, 99), (50, 50)] {
            for _ in 0..200 {
                let (found_x, found_y) = Map::find_random_free_cell_around(&cells, SIZE, SIZE, x, y, &mut rng);
                assert!(found_x < SIZE && found_y < SIZE, "({found_x},{found_y}) outside the map");
                assert!(
                    found_x.abs_diff(x) <= 1 && found_y.abs_diff(y) <= 1,
                    "({found_x},{found_y}) outside 3x3 around ({x},{y})"
                );
            }
        }
    }
}

#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod mob_death_safety {
    use std::sync::Arc;
    use std::thread;

    use crate::server::map_instance_loop::MapInstanceLoop;
    use crate::server::model::events::client_notification::Notification;
    use crate::server::model::events::map_event::{MapEvent, MobDropItems};
    use crate::server::model::tasks_queue::TasksQueue;
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::server::service::map_instance_service::MapInstanceService;
    use crate::server::service::mob_service::MobService;
    use crate::tests::common;
    use crate::tests::common::create_mpsc;
    use crate::tests::common::map_instance_helper::{create_empty_map_instance_state, create_spawning_map_instance};
    use crate::tests::map_instance_service_test::before_each;

    const HORONG: i16 = 1129;
    const TREASURE_BOX41: i16 = 1938;
    const UNKNOWN_DROP_ITEM: i32 = 12999;
    const GUARANTEED_DROP_ITEM: i32 = 1752;
    const REQUESTER: u32 = 150000;

    #[test]
    fn mob_drop_items_skips_unknown_item() {
        let context = before_each();
        let mut state = create_empty_map_instance_state();
        let event = MobDropItems {
            owner_id: REQUESTER,
            mob_id: TREASURE_BOX41,
            mob_x: 10,
            mob_y: 10,
        };

        let drops = context.map_instance_service.mob_drop_items(&mut state, event);

        assert!(drops.iter().all(|drop| drop.item_id != UNKNOWN_DROP_ITEM));
    }

    #[test]
    fn mob_drop_items_keeps_guaranteed_known_drop() {
        let context = before_each();
        let mut state = create_empty_map_instance_state();
        let event = MobDropItems {
            owner_id: REQUESTER,
            mob_id: HORONG,
            mob_x: 10,
            mob_y: 10,
        };

        let drops = context.map_instance_service.mob_drop_items(&mut state, event);

        let guaranteed = drops
            .iter()
            .find(|drop| drop.item_id == GUARANTEED_DROP_ITEM)
            .expect("guaranteed drop missing");
        assert!(guaranteed.location.x.abs_diff(10) <= 1 && guaranteed.location.y.abs_diff(10) <= 1);
        assert!(state.get_dropped_item(guaranteed.map_item_id).is_some());
    }

    #[test]
    fn map_loop_survives_panicking_event_and_runs_rest_of_batch() {
        common::before_all();
        let (sender, receiver) = create_mpsc::<Notification>();
        thread::spawn(move || for _ in receiver.iter() {});
        let instance = create_spawning_map_instance("evpanic", 3, 800_000, sender.clone());
        let service = MapInstanceService::new(
            sender.clone(),
            GlobalConfigService::instance(),
            MobService::new(sender, GlobalConfigService::instance()),
            Arc::new(TasksQueue::new()),
        );
        service.spawn_mobs(instance.map(), instance.state_mut().as_mut());
        assert!(instance.state().mobs().values().any(|mob| mob.is_present()), "no mob spawned");

        MapInstanceLoop::handle_map_events(
            &instance,
            &service,
            vec![
                MapEvent::MobDropItems(MobDropItems {
                    owner_id: REQUESTER,
                    mob_id: i16::MAX,
                    mob_x: 10,
                    mob_y: 10,
                }),
                MapEvent::AdminKillAllMobs(REQUESTER),
            ],
            0,
        );

        assert!(instance.state().mobs().values().all(|mob| !mob.is_present()));
        assert_eq!(instance.panics(), 1);
    }
}

#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod spawn_loader {
    use crate::server::boot::mob_spawn_loader::parse_spawn_line;
    use crate::server::model::mob_spawn::MobType;
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::tests::common;

    fn parse(line: &str) -> Result<Option<crate::server::model::mob_spawn::MobSpawn>, String> {
        common::before_all();
        parse_spawn_line(line, 7, GlobalConfigService::instance().config())
    }

    #[test]
    fn spawn_line_parses_respawn_delays() {
        let spawn = parse("prt_fild08,0,0\tmonster\tPoring\t1002,10,5000,1000").unwrap().unwrap();
        assert_eq!(spawn.fixed_delay_in_ms, 5000);
        assert_eq!(spawn.random_variance_delay_in_ms, 1000);
    }

    #[test]
    fn spawn_line_parses_boss_respawn_delays() {
        let spawn = parse("gld_dun01,0,0\tboss_monster\tEddga\t1115,1,28800000,600000,1")
            .unwrap()
            .unwrap();
        assert_eq!(spawn.fixed_delay_in_ms, 28_800_000);
        assert_eq!(spawn.random_variance_delay_in_ms, 600_000);
        assert!(matches!(spawn.mob_type, MobType::Mvp));
    }

    #[test]
    fn spawn_line_rejects_bad_delay() {
        let line = "prt_fild08,0,0\tmonster\tPoring\t1002,10,abc,1000";
        let error = parse(line).unwrap_err();
        assert!(error.contains(line), "{error}");
    }

    #[test]
    fn spawn_line_keeps_existing_fields() {
        let spawn = parse("pay_fild01,100,120,20,15\tmonster\tPoring\t1002,5").unwrap().unwrap();
        assert_eq!(spawn.map_name, "pay_fild01");
        assert_eq!((spawn.x, spawn.y, spawn.x_size, spawn.y_size), (100, 120, 20, 15));
        assert_eq!((spawn.mob_id, spawn.to_spawn_amount, spawn.id), (1002, 5, 7));
        assert_eq!((spawn.fixed_delay_in_ms, spawn.random_variance_delay_in_ms), (0, 0));
        assert!(parse("// pay_fild01,100,120\tmonster\tPoring\t1002,5").unwrap().is_none());
        assert!(parse("").unwrap().is_none());
        assert!(parse("prt_fild08,0,0\tscript\tNpc\t1,2").unwrap().is_none());
    }
}

#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod spawn_tests {
    use crate::server::model::mob_spawn::MobType;
    use crate::server::state::map_instance::MapInstanceState;
    use crate::tests::common::map_instance_helper::{PoringSpawn, cells_walkable_only_at, create_spawn_state, walkable_cells};
    use crate::tests::map_instance_service_test::{MapInstanceServiceTestContext, before_each};

    const T0: u128 = 1_000_000;

    fn present_mobs(state: &MapInstanceState) -> Vec<(u32, u16, u16)> {
        let mut mobs: Vec<(u32, u16, u16)> = state.mobs().values().filter(|m| m.is_present()).map(|m| (m.id, m.x, m.y)).collect();
        mobs.sort();
        mobs
    }

    fn kill_first_present(context: &MapInstanceServiceTestContext, state: &mut MapInstanceState, tick: u128) {
        let id = present_mobs(state)[0].0;
        context.map_instance_service.mob_die(state, id, 0, tick);
        context.map_instance_service.remove_dead_mobs(state);
    }

    fn spawn_at_origin_zone(
        spawn: PoringSpawn,
        size: u16,
    ) -> (
        MapInstanceServiceTestContext,
        MapInstanceState,
        &'static crate::server::model::map::Map,
    ) {
        let context = before_each();
        let (map, state) = create_spawn_state(spawn.build(), size, size, walkable_cells(size, size));
        (context, state, map)
    }

    #[test]
    fn mob_respawns_only_after_fixed_delay() {
        let spawn = PoringSpawn {
            x: 50,
            y: 50,
            fixed_delay_in_ms: 10_000,
            ..Default::default()
        };
        let (context, mut state, map) = spawn_at_origin_zone(spawn, 100);
        context.map_instance_service.spawn_mobs_at(map, &mut state, T0);
        assert_eq!(present_mobs(&state).len(), 1);
        kill_first_present(&context, &mut state, T0);
        context.map_instance_service.spawn_mobs_at(map, &mut state, T0 + 9_999);
        assert_eq!(present_mobs(&state).len(), 0);
        context.map_instance_service.spawn_mobs_at(map, &mut state, T0 + 10_000);
        assert_eq!(present_mobs(&state).len(), 1);
    }

    #[test]
    fn mob_respawn_delay_includes_variance() {
        let spawn = PoringSpawn {
            x: 50,
            y: 50,
            fixed_delay_in_ms: 10_000,
            random_variance_delay_in_ms: 4_000,
            ..Default::default()
        };
        let (context, mut state, map) = spawn_at_origin_zone(spawn, 100);
        context.map_instance_service.spawn_mobs_at(map, &mut state, T0);
        kill_first_present(&context, &mut state, T0);
        context.map_instance_service.spawn_mobs_at(map, &mut state, T0 + 9_999);
        assert_eq!(present_mobs(&state).len(), 0);
        context.map_instance_service.spawn_mobs_at(map, &mut state, T0 + 14_000);
        assert_eq!(present_mobs(&state).len(), 1);
    }

    #[test]
    fn mob_without_delay_respawns_next_pass() {
        let spawn = PoringSpawn {
            x: 50,
            y: 50,
            ..Default::default()
        };
        let (context, mut state, map) = spawn_at_origin_zone(spawn, 100);
        context.map_instance_service.spawn_mobs_at(map, &mut state, T0);
        kill_first_present(&context, &mut state, T0);
        assert_eq!(present_mobs(&state).len(), 0);
        context.map_instance_service.spawn_mobs_at(map, &mut state, T0);
        assert_eq!(present_mobs(&state).len(), 1);
    }

    #[test]
    fn each_dead_mob_respawns_on_its_own_timer() {
        let spawn = PoringSpawn {
            x: 50,
            y: 50,
            amount: 3,
            fixed_delay_in_ms: 10_000,
            ..Default::default()
        };
        let (context, mut state, map) = spawn_at_origin_zone(spawn, 100);
        context.map_instance_service.spawn_mobs_at(map, &mut state, T0);
        assert_eq!(present_mobs(&state).len(), 3);
        kill_first_present(&context, &mut state, T0);
        kill_first_present(&context, &mut state, T0 + 5_000);
        context.map_instance_service.spawn_mobs_at(map, &mut state, T0 + 9_999);
        assert_eq!(present_mobs(&state).len(), 1);
        context.map_instance_service.spawn_mobs_at(map, &mut state, T0 + 10_000);
        assert_eq!(present_mobs(&state).len(), 2);
        context.map_instance_service.spawn_mobs_at(map, &mut state, T0 + 15_000);
        assert_eq!(present_mobs(&state).len(), 3);
    }

    #[test]
    fn delayed_spawn_spawns_immediately_on_first_pass() {
        let spawn = PoringSpawn {
            x: 50,
            y: 50,
            fixed_delay_in_ms: 28_800_000,
            mob_type: MobType::Mvp,
            ..Default::default()
        };
        let (context, mut state, map) = spawn_at_origin_zone(spawn, 100);
        context.map_instance_service.spawn_mobs_at(map, &mut state, T0);
        assert_eq!(present_mobs(&state).len(), 1);
    }

    #[test]
    fn zone_spawn_spreads_inside_zone() {
        let spawn = PoringSpawn {
            x: 50,
            y: 50,
            x_size: 5,
            y_size: 5,
            amount: 30,
            ..Default::default()
        };
        let (context, mut state, map) = spawn_at_origin_zone(spawn, 100);
        context.map_instance_service.spawn_mobs_at(map, &mut state, T0);
        let mobs = present_mobs(&state);
        assert_eq!(mobs.len(), 30);
        assert!(
            mobs.iter().all(|(_, x, y)| (45..=55).contains(x) && (45..=55).contains(y)),
            "{mobs:?}"
        );
        let distinct: std::collections::HashSet<(u16, u16)> = mobs.iter().map(|(_, x, y)| (*x, *y)).collect();
        assert!(distinct.len() >= 2);
    }

    #[test]
    fn zone_spawn_uses_walkable_cell() {
        let context = before_each();
        let spawn = PoringSpawn {
            x: 50,
            y: 50,
            x_size: 5,
            y_size: 5,
            amount: 10,
            ..Default::default()
        };
        let (map, mut state) = create_spawn_state(spawn.build(), 100, 100, cells_walkable_only_at(100, 100, &[(53, 52)]));
        context.map_instance_service.spawn_mobs_at(map, &mut state, T0);
        let mobs = present_mobs(&state);
        assert_eq!(mobs.len(), 10);
        assert!(mobs.iter().all(|(_, x, y)| (*x, *y) == (53, 52)), "{mobs:?}");
    }

    #[test]
    fn fixed_spawn_on_unwalkable_cell_moves_to_nearest_walkable() {
        let context = before_each();
        let spawn = PoringSpawn {
            x: 50,
            y: 50,
            amount: 3,
            ..Default::default()
        };
        let (map, mut state) = create_spawn_state(spawn.build(), 100, 100, cells_walkable_only_at(100, 100, &[(51, 50), (80, 80)]));
        context.map_instance_service.spawn_mobs_at(map, &mut state, T0);
        let mobs = present_mobs(&state);
        assert_eq!(mobs.len(), 3);
        assert!(mobs.iter().all(|(_, x, y)| (*x, *y) == (51, 50)), "{mobs:?}");
    }

    #[test]
    fn zone_spawn_clamps_to_map_bounds() {
        let spawn = PoringSpawn {
            x: 2,
            y: 2,
            x_size: 10,
            y_size: 10,
            amount: 30,
            ..Default::default()
        };
        let (context, mut state, map) = spawn_at_origin_zone(spawn, 100);
        context.map_instance_service.spawn_mobs_at(map, &mut state, T0);
        let mobs = present_mobs(&state);
        assert_eq!(mobs.len(), 30);
        assert!(mobs.iter().all(|(_, x, y)| *x <= 12 && *y <= 12), "{mobs:?}");
    }

    #[test]
    fn random_spawn_uses_walkable_cell() {
        let context = before_each();
        let spawn = PoringSpawn {
            amount: 10,
            ..Default::default()
        };
        let walkable: Vec<(u16, u16)> = (0..10)
            .flat_map(|x| (0..10).map(move |y| (x, y)))
            .filter(|(x, _)| x % 2 == 0)
            .collect();
        let (map, mut state) = create_spawn_state(spawn.build(), 10, 10, cells_walkable_only_at(10, 10, &walkable));
        context.map_instance_service.spawn_mobs_at(map, &mut state, T0);
        let mobs = present_mobs(&state);
        assert_eq!(mobs.len(), 10);
        assert!(mobs.iter().all(|(_, x, y)| walkable.contains(&(*x, *y))), "{mobs:?}");
    }
}
