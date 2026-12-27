#![allow(dead_code)]

use std::sync::Arc;

use tokio::runtime::Runtime;

use crate::repository::CharacterRepository;
use crate::server::model::events::client_notification::Notification;
use crate::server::model::events::game_event::GameEvent;
use crate::server::model::events::persistence_event::PersistenceEvent;
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::service::character::character_service::CharacterService;
use crate::server::service::character::skill_tree_service::SkillTreeService;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::status_service::StatusService;
use crate::tests::common;
use crate::tests::common::sync_helper::CountDownLatch;
use crate::tests::common::{TestContext, create_mpsc, test_script_vm};

pub(crate) struct CharacterServiceTestContext {
    pub(crate) test_context: TestContext,
    pub(crate) character_service: CharacterService,
    server_task_queue: Arc<TasksQueue<GameEvent>>,
    runtime: Arc<Runtime>,
}

impl CharacterServiceTestContext {
    pub fn runtime(&self) -> &Runtime {
        self.runtime.as_ref()
    }
}

pub(crate) fn before_each(character_repository: Arc<dyn CharacterRepository + Sync>) -> CharacterServiceTestContext {
    before_each_with_latch(character_repository, 0)
}

pub(crate) fn before_each_with_latch(
    character_repository: Arc<dyn CharacterRepository + Sync>,
    latch_size: usize,
) -> CharacterServiceTestContext {
    common::before_all();
    let (client_notification_sender, client_notification_receiver) = create_mpsc::<Notification>();
    let (persistence_event_sender, persistence_event_receiver) = create_mpsc::<PersistenceEvent>();
    let count_down_latch = CountDownLatch::new(latch_size);
    let server_task_queue = Arc::new(TasksQueue::new());
    StatusService::init(GlobalConfigService::instance(), test_script_vm());
    CharacterServiceTestContext {
        test_context: TestContext::new(
            client_notification_sender.clone(),
            client_notification_receiver,
            persistence_event_sender.clone(),
            persistence_event_receiver,
            count_down_latch,
        ),
        character_service: CharacterService::new(
            client_notification_sender.clone(),
            persistence_event_sender,
            character_repository,
            GlobalConfigService::instance(),
            SkillTreeService::new(client_notification_sender.clone(), GlobalConfigService::instance()),
            StatusService::instance(),
            server_task_queue.clone(),
        ),
        server_task_queue,
        runtime: Arc::new(Runtime::new().unwrap()),
    }
}

#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod tests {
    use crate::tests::common::db_job_helper::set_zeny_now;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::sync::atomic::Ordering::Relaxed;
    use std::time::Duration;

    use async_trait::async_trait;
    use models::enums::bonus::BonusType;
    use models::enums::class::JobName;
    use models::enums::look::LookType;
    use models::enums::skill_enums::SkillEnum;
    use models::enums::status::StatusTypes;
    use models::enums::{EnumWithMaskValueU64, EnumWithNumberValue, EnumWithStringValue};
    use models::status::KnownSkill;
    use models::status_bonus::{StatusBonusFlag, TemporaryStatusBonus};
    use movement::position::Position;
    use packets::packets::{
        Packet, PacketZcCameraView, PacketZcNotifyMove, PacketZcLongParChange, PacketZcNotifyEffect, PacketZcNotifyStandEntry, PacketZcParChange,
        PacketZcSkillInfoList, PacketZcSpriteChange, PacketZcStatusChangeAck, PacketZcStatusValues,
    };
    use sqlx::Error;

    use crate::repository::CharacterRepository;
    use crate::server::model::camera_view::CameraView;
    use crate::server::model::events::client_notification::Notification;
    use crate::server::model::events::game_event::{CharacterKillMonster, CharacterLook, CharacterUpdateStat};
    use crate::server::model::events::map_event::{MapEvent, MobDropItems};
    use crate::server::model::events::persistence_event::{
        IncreaseSkillLevel, PersistenceEvent, ResetSkills, SavePositionUpdate, StatusUpdate,
    };
    use crate::server::model::map_instance::MapInstanceKey;
    use crate::server::model::map_item::ToMapItem;
    use crate::server::model::movement::Movement;
    use crate::server::model::tasks_queue::TasksQueue;
    use crate::server::service::global_config_service::GlobalConfigService;
    use crate::server::service::status_service::StatusService;
    use crate::tests::character_service_tests::{GameEvent, before_each, before_each_with_latch};
    use crate::tests::common::assert_helper::{
        NotificationExpectation, SentPacket, has_sent_notification, has_sent_persistence_event, task_queue_contains_event,
        task_queue_contains_event_at_tick, task_queue_not_contains_event,
    };
    use crate::tests::common::character_helper::{add_items_in_inventory, create_character, equip_item_from_id};
    use crate::tests::common::map_instance_helper::{
        create_empty_map_instance, create_empty_map_instance_state, create_named_map_instance,
    };
    use crate::tests::common::mob_helper::create_mob;
    use crate::tests::common::mocked_repository;
    use crate::tests::common::server_helper::{create_empty_server_state, fov_grid_for};
    use crate::util::tick::get_tick;
    use crate::{
        assert_sent_packet_in_current_packetver, assert_sent_persistence_event, assert_task_queue_contains_event,
        assert_task_queue_contains_event_at_tick, assert_task_queue_does_not_contains_event,
    };

    #[test]
    fn test_max_weight() {
        // Given
        let context = before_each(mocked_repository());
        struct WeightExpectation<'a> {
            job: &'a str,
            str: u16,
            expected_max_weight: u32,
        }
        // Note that client side display weight values / 10.
        let expectations = vec![
            WeightExpectation {
                job: "Novice",
                str: 1,
                expected_max_weight: 20300,
            },
            WeightExpectation {
                job: "Archer",
                str: 1,
                expected_max_weight: 26300,
            },
            WeightExpectation {
                job: "Blacksmith",
                str: 1,
                expected_max_weight: 30300,
            },
            WeightExpectation {
                job: "Swordsman",
                str: 1,
                expected_max_weight: 28300,
            },
            WeightExpectation {
                job: "Swordsman",
                str: 50,
                expected_max_weight: 43000,
            },
        ];
        for expectation in expectations.iter() {
            let mut character = create_character();
            character.status.str = expectation.str;
            character.status.job = JobName::from_string(expectation.job).value() as u32;
            // When
            let max_weight = context.character_service.max_weight(&character);
            // Then
            assert_eq!(
                max_weight, expectation.expected_max_weight,
                "Expected max weight to be {} but was {} for class {}",
                expectation.expected_max_weight, max_weight, expectation.job
            );
        }
    }

    #[test]
    fn test_can_carry_weight() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.str = 1;
        character.status.job = JobName::from_string("Novice").value() as u32;
        let phracon = GlobalConfigService::instance().get_item_by_name("Phracon");

        // When
        add_items_in_inventory(&mut character, "Phracon", 80); // Phracon weight is 200
        let can_carry = context.character_service.can_carry_weight(&character, phracon.weight as u32);
        // Then
        assert!(can_carry);

        // When
        add_items_in_inventory(&mut character, "Phracon", 11);
        let can_carry = context.character_service.can_carry_weight(&character, phracon.weight as u32);
        // Then
        assert!(!can_carry)
    }

    #[test]
    fn test_can_carry_weight_should_not_wrap() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.str = 1;
        character.status.job = JobName::from_string("Novice").value() as u32;
        add_items_in_inventory(&mut character, "Phracon", 1);
        let current_weight = character.weight();
        // When
        let can_carry = context
            .character_service
            .can_carry_weight(&character, u32::MAX - current_weight + 50);
        // Then
        assert!(!can_carry);
    }

    #[test]
    fn test_change_map_should_clear_movement() {
        // Given
        let context = before_each(mocked_repository());
        let map_instance_key = MapInstanceKey::new("geffen.gat".to_string(), 0);
        let mut character = create_character();
        character.movements = vec![Movement::new(100, 100, get_tick())];
        assert!(!character.movements.is_empty());
        // When
        context
            .character_service
            .change_map(&map_instance_key, Position { x: 120, y: 120, dir: 0 }, &mut character);
        // Then
        assert!(character.movements.is_empty());
    }

    #[test]
    fn test_change_map_should_update_position() {
        // Given
        let context = before_each(mocked_repository());
        let map_instance_key = MapInstanceKey::new("geffen.gat".to_string(), 0);
        let mut character = create_character();
        character.x = 99;
        character.y = 99;
        // When
        context
            .character_service
            .change_map(&map_instance_key, Position { x: 120, y: 120, dir: 0 }, &mut character);
        // Then
        assert_eq!(character.x(), 120);
        assert_eq!(character.y(), 120);
    }

    #[test]
    fn test_change_map_should_defer_position_update_in_db() {
        // Given
        let context = before_each(mocked_repository());
        let map_instance_key = MapInstanceKey::new("geffen.gat".to_string(), 0);
        let mut character = create_character();
        // When
        context
            .character_service
            .change_map(&map_instance_key, Position { x: 120, y: 120, dir: 0 }, &mut character);
        // Then
        let expected = PersistenceEvent::SaveCharacterPosition(SavePositionUpdate {
            char_id: character.char_id,
            account_id: character.account_id,
            map_name: "geffen.gat".to_string(),
            x: 120,
            y: 120,
        });
        context.test_context.wait_for_persistence_event(&expected);
        assert_sent_persistence_event!(context, expected);
    }

    #[test]
    fn test_change_map_should_update_map() {
        // Given
        let context = before_each(mocked_repository());
        let map_instance_key = MapInstanceKey::new("geffen.gat".to_string(), 1);
        let mut character = create_character();
        character.x = 99;
        character.y = 99;
        // When
        context
            .character_service
            .change_map(&map_instance_key, Position { x: 120, y: 120, dir: 0 }, &mut character);
        // Then
        assert_eq!(character.map_instance_key.map_name(), &"geffen.gat".to_string());
        assert_eq!(character.map_instance_key.map_instance(), 1);
    }

    #[test]
    fn test_change_look_should_defer_update_in_db() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        let character_look = CharacterLook {
            char_id: character.char_id,
            look_type: LookType::Hair,
            look_value: 10,
        };
        // When
        context.character_service.change_look(character_look, &mut character);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(2, Duration::from_millis(200));
        assert_eq!(10, character.get_look(LookType::Hair));
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id,
                db_column: "hair".to_string(),
                value: 10,
            })
        );
    }

    #[test]
    fn change_look_returns_none_for_unpersisted_look() {
        // Given
        let mut character = create_character();
        // When
        let shoes_column = character.change_look(LookType::Shoes, 1);
        let job_column = character.change_look(LookType::Job, 1);
        // Then
        assert_eq!(None, shoes_column);
        assert_eq!(None, job_column);
    }

    #[test]
    fn change_look_maps_every_persisted_look_to_column() {
        // Given
        let mut character = create_character();
        let expected = [
            (LookType::Hair, "hair"),
            (LookType::HairColor, "hair_color"),
            (LookType::ClothesColor, "clothes_color"),
            (LookType::Body, "body"),
            (LookType::Weapon, "weapon"),
            (LookType::Shield, "shield"),
            (LookType::HeadBottom, "head_bottom"),
            (LookType::HeadTop, "head_top"),
            (LookType::HeadMid, "head_mid"),
            (LookType::Robe, "robe"),
        ];
        for (look, column) in expected {
            // When
            let result = character.change_look(look, 3);
            // Then
            assert_eq!(Some(column.to_string()), result, "{look:?}");
        }
    }

    #[test]
    fn test_change_look_should_notify_area() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        let character_look = CharacterLook {
            char_id: character.char_id,
            look_type: LookType::Hair,
            look_value: 10,
        };
        // When
        context.character_service.change_look(character_look, &mut character);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(2, Duration::from_millis(200));
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_fov(
                character.x,
                character.y,
                vec![SentPacket::with_id(PacketZcSpriteChange::PACKET_ID)]
            )
        );
    }

    #[test]
    fn test_change_sprite_should_notify_area() {
        // Given
        let context = before_each(mocked_repository());
        let character = create_character();
        // When
        context.character_service.change_sprite(&character, LookType::Hair, 10, 0);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_fov(
                character.x,
                character.y,
                vec![SentPacket::with_id(PacketZcSpriteChange::PACKET_ID)]
            )
        );
    }

    #[test]
    fn test_script_zeny_should_follow_db_result_and_notify_client() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        // When
        set_zeny_now(&context.character_service, context.runtime(), &mut character, 100);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        assert_eq!(character.status.zeny, 100);
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(character.char_id, vec![SentPacket::with_id(PacketZcLongParChange::PACKET_ID)])
        );
    }

    #[test]
    fn test_script_zeny_above_maximum_should_be_skipped() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        let zeny_before = character.status.zeny;
        // When
        set_zeny_now(
            &context.character_service,
            context.runtime(),
            &mut character,
            i32::MAX as u32 + 1,
        );
        // Then
        assert_eq!(character.status.zeny, zeny_before);
    }

    #[test]
    fn test_update_hp_and_sp_should_update_and_notify_client() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        // When
        context.character_service.update_hp_sp(&mut character, 150, 175);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        assert_eq!(character.status.hp, 150);
        assert_eq!(character.status.sp, 175);
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(character.char_id, vec![SentPacket::with_count(PacketZcParChange::PACKET_ID, 2)])
        );
    }

    #[test]
    fn test_update_base_level_should_be_bound_by_min_and_max_level() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        // When
        context.character_service.update_base_level(&mut character, Some(78), None);
        // Then
        assert_eq!(character.status.base_level, 78);
        // When
        context.character_service.update_base_level(&mut character, Some(788), None);
        // Then
        assert_eq!(character.status.base_level, 99);
        // When
        context.character_service.update_base_level(&mut character, None, Some(-6));
        // Then
        assert_eq!(character.status.base_level, 93);
        // When
        context.character_service.update_base_level(&mut character, None, Some(10));
        // Then
        assert_eq!(character.status.base_level, 99);
        // When
        context.character_service.update_base_level(&mut character, None, Some(-150));
        // Then
        assert_eq!(character.status.base_level, 1);
        // When
        context.character_service.update_base_level(&mut character, Some(66), Some(10));
        // Then
        assert_eq!(character.status.base_level, 66);
    }

    #[test]
    fn update_base_level_saturates_on_huge_delta() {
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.base_level = 1;

        context.character_service.update_base_level(&mut character, None, Some(i32::MAX));

        assert_eq!(
            character.status.base_level,
            GlobalConfigService::instance().config().game.max_base_level
        );
    }

    #[test]
    fn update_job_level_saturates_on_huge_negative_delta() {
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.job = JobName::Paladin.value() as u32;
        character.status.job_level = 10;

        context.character_service.update_job_level(&mut character, None, Some(i32::MIN));

        assert_eq!(character.status.job_level, 1);
    }

    #[test]
    fn test_update_base_level_should_defer_update_in_db() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        // When
        context.character_service.update_base_level(&mut character, Some(78), None);
        // Then
        assert_eq!(character.status.base_level, 78);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(5, Duration::from_millis(200));
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id,
                db_column: "base_level".to_string(),
                value: 78,
            })
        );
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id,
                db_column: "status_point".to_string(),
                value: 849,
            })
        );
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(character.char_id, vec![SentPacket::with_id(PacketZcParChange::PACKET_ID)])
        );
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_fov(
                character.x,
                character.y,
                vec![SentPacket::with_id(PacketZcNotifyEffect::PACKET_ID)]
            )
        );
    }

    #[test]
    fn test_update_base_level_should_return_delta() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        // When
        let delta = context.character_service.update_base_level(&mut character, Some(78), None);
        // Then
        assert_eq!(delta, 77);
    }

    #[test]
    fn test_update_base_level_should_update_status_point_when_leveling_up_or_down() {
        // Given
        let context = before_each(mocked_repository());
        struct Scenarii {
            source_level: u16,
            target_level: u16,
            source_not_allocated_point: u32,
            target_not_allocated_point: u32,
        }

        let scenario = vec![
            Scenarii {
                source_level: 1,
                target_level: 10,
                source_not_allocated_point: 0,
                target_not_allocated_point: 32,
            },
            Scenarii {
                source_level: 10,
                target_level: 63,
                source_not_allocated_point: 0,
                target_not_allocated_point: 520,
            },
            Scenarii {
                source_level: 63,
                target_level: 74,
                source_not_allocated_point: 6,
                target_not_allocated_point: 184,
            },
            Scenarii {
                source_level: 74,
                target_level: 72,
                source_not_allocated_point: 184,
                target_not_allocated_point: 150,
            },
            Scenarii {
                source_level: 74,
                target_level: 60,
                source_not_allocated_point: 184,
                target_not_allocated_point: 0,
            },
            Scenarii {
                source_level: 74,
                target_level: 87,
                source_not_allocated_point: 184,
                target_not_allocated_point: 426,
            },
            Scenarii {
                source_level: 87,
                target_level: 92,
                source_not_allocated_point: 426,
                target_not_allocated_point: 528,
            },
        ];
        for scenarii in scenario {
            let mut character = create_character();
            character.status.base_level = scenarii.source_level as u32;
            character.status.status_point = scenarii.source_not_allocated_point;
            // When
            context
                .character_service
                .update_base_level(&mut character, Some(scenarii.target_level as u32), None);
            let status_point_count = character.status.status_point;
            // Then
            assert_eq!(
                status_point_count, scenarii.target_not_allocated_point,
                "Expected character at level {} when leveling up/down to {} to have {} status point but got {}",
                scenarii.source_level, scenarii.target_level, scenarii.target_not_allocated_point, status_point_count
            );
        }
    }

    #[test]
    fn test_update_base_level_should_reset_stats_when_leveling_down_and_has_allocated_more_status_point_than_supported_by_the_level() {
        // Given
        let context = before_each(mocked_repository());
        struct Scenarii<'a> {
            source_level: u16,
            target_level: u16,
            job: &'a str,
            source_str: u16,
            source_agi: u16,
            source_dex: u16,
            source_int: u16,
            source_luk: u16,
            source_vit: u16,
            target_str: u16,
            target_agi: u16,
            target_dex: u16,
            target_int: u16,
            target_luk: u16,
            target_vit: u16,
            source_allocated_status_point: u32,
            target_allocated_status_point: u32,
            source_available_status_point: u32,
            target_available_status_point: u32,
        }

        let scenario = vec![
            Scenarii {
                source_level: 63,
                target_level: 60,
                job: "Thief",
                source_str: 31,
                source_agi: 77,
                source_dex: 33,
                source_int: 1,
                source_luk: 1,
                source_vit: 1,
                target_str: 1,
                target_agi: 1,
                target_dex: 1,
                target_int: 1,
                target_luk: 1,
                target_vit: 1,
                source_allocated_status_point: 594,
                target_allocated_status_point: 0,
                source_available_status_point: 6,
                target_available_status_point: 555,
            },
            Scenarii {
                source_level: 92,
                target_level: 82,
                job: "Clown",
                source_str: 20,
                source_agi: 3,
                source_dex: 91,
                source_int: 4,
                source_luk: 1,
                source_vit: 1,
                target_str: 20,
                target_agi: 3,
                target_dex: 91,
                target_int: 4,
                target_luk: 1,
                target_vit: 1,
                source_allocated_status_point: 597,
                target_allocated_status_point: 597,
                source_available_status_point: 577,
                target_available_status_point: 378,
            },
        ];
        for scenarii in scenario {
            let mut character = create_character();
            character.status.job = JobName::from_string(scenarii.job).value() as u32;
            character.status.base_level = scenarii.source_level as u32;
            character.status.str = scenarii.source_str;
            character.status.agi = scenarii.source_agi;
            character.status.dex = scenarii.source_dex;
            character.status.int = scenarii.source_int;
            character.status.luk = scenarii.source_luk;
            character.status.vit = scenarii.source_vit;
            character.status.status_point = scenarii.source_available_status_point;
            assert_eq!(
                context.character_service.get_spent_status_point(&character),
                scenarii.source_allocated_status_point
            );
            // When
            context
                .character_service
                .update_base_level(&mut character, Some(scenarii.target_level as u32), None);
            let status_point_count = character.status.status_point;
            // Then
            assert_eq!(
                context.character_service.get_spent_status_point(&character),
                scenarii.target_allocated_status_point,
                "Expected character of class {} at level {} when down leveling to {} to have {} allocated stats but got {}",
                scenarii.job,
                scenarii.source_level,
                scenarii.target_level,
                scenarii.target_allocated_status_point,
                context.character_service.get_spent_status_point(&character)
            );
            assert_eq!(
                status_point_count, scenarii.target_available_status_point,
                "Expected character of class {} at level {} when down leveling to {} to have {} available status point but got {}",
                scenarii.job, scenarii.source_level, scenarii.target_level, scenarii.target_available_status_point, status_point_count
            );
            if scenarii.target_allocated_status_point == 0 {
                assert_eq!(character.status.str, 1);
                assert_eq!(character.status.dex, 1);
                assert_eq!(character.status.agi, 1);
                assert_eq!(character.status.vit, 1);
                assert_eq!(character.status.int, 1);
                assert_eq!(character.status.luk, 1);
            }
        }
    }

    #[test]
    fn test_update_job_level_should_be_bound_by_min_and_max_level() {
        // Given
        let context = before_each(mocked_repository());
        struct Scenarii {
            job: usize,
            job_level: u32,
            maybe_new_job_level: Option<u32>,
            maybe_job_level_delta: Option<i32>,
            expected: u32,
        }
        let scenario = vec![
            Scenarii {
                job: JobName::Paladin.value(),
                job_level: 1,
                maybe_new_job_level: Some(68),
                maybe_job_level_delta: None,
                expected: 68,
            },
            Scenarii {
                job: JobName::Paladin.value(),
                job_level: 68,
                maybe_new_job_level: Some(788),
                maybe_job_level_delta: None,
                expected: 70,
            },
            Scenarii {
                job: JobName::Paladin.value(),
                job_level: 70,
                maybe_new_job_level: None,
                maybe_job_level_delta: Some(-6),
                expected: 64,
            },
            Scenarii {
                job: JobName::Paladin.value(),
                job_level: 64,
                maybe_new_job_level: None,
                maybe_job_level_delta: Some(5),
                expected: 69,
            },
            Scenarii {
                job: JobName::Paladin.value(),
                job_level: 69,
                maybe_new_job_level: None,
                maybe_job_level_delta: Some(-150),
                expected: 1,
            },
            Scenarii {
                job: JobName::Paladin.value(),
                job_level: 1,
                maybe_new_job_level: Some(66),
                maybe_job_level_delta: Some(10),
                expected: 66,
            },
            Scenarii {
                job: JobName::Novice.value(),
                job_level: 1,
                maybe_new_job_level: Some(15),
                maybe_job_level_delta: None,
                expected: 10,
            },
            Scenarii {
                job: JobName::Archer.value(),
                job_level: 1,
                maybe_new_job_level: Some(60),
                maybe_job_level_delta: None,
                expected: 50,
            },
            Scenarii {
                job: JobName::Bard.value(),
                job_level: 1,
                maybe_new_job_level: Some(60),
                maybe_job_level_delta: None,
                expected: 50,
            },
            Scenarii {
                job: JobName::NoviceHigh.value(),
                job_level: 1,
                maybe_new_job_level: Some(60),
                maybe_job_level_delta: None,
                expected: 10,
            },
            Scenarii {
                job: JobName::ArcherHigh.value(),
                job_level: 1,
                maybe_new_job_level: Some(60),
                maybe_job_level_delta: None,
                expected: 50,
            },
            Scenarii {
                job: JobName::Clown.value(),
                job_level: 1,
                maybe_new_job_level: Some(80),
                maybe_job_level_delta: None,
                expected: 70,
            },
        ];
        for scenarii in scenario {
            let mut character = create_character();
            character.status.job_level = scenarii.job_level;
            character.status.job = scenarii.job as u32;
            // When
            context
                .character_service
                .update_job_level(&mut character, scenarii.maybe_new_job_level, scenarii.maybe_job_level_delta);
            // Then
            assert_eq!(
                character.status.job_level, scenarii.expected,
                "Expected character of class {} to be level {} but was {}",
                scenarii.job, scenarii.expected, character.status.job_level
            );
        }
    }

    #[test]
    fn test_update_job_level_should_defer_update_in_db() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.job = JobName::Paladin.value() as u32;
        // When
        context.character_service.update_job_level(&mut character, Some(68), None);
        // Then
        assert_eq!(character.status.job_level, 68);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(6, Duration::from_millis(200));
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id,
                db_column: "job_level".to_string(),
                value: 68,
            })
        );
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id,
                db_column: "skill_point".to_string(),
                value: 67,
            })
        );
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(character.char_id, vec![SentPacket::with_id(PacketZcParChange::PACKET_ID)])
        );
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_fov(
                character.x,
                character.y,
                vec![SentPacket::with_id(PacketZcNotifyEffect::PACKET_ID)]
            )
        );
    }

    #[test]
    fn test_allocated_skills_point_should_exclude_platinium_skills() {
        // Given
        let context = before_each(mocked_repository());
        struct Scenarii {
            expected_allocated_points: u8,
            skills: Vec<KnownSkill>,
        }
        let scenario = vec![
            Scenarii {
                expected_allocated_points: 25,
                skills: vec![
                    KnownSkill {
                        value: SkillEnum::from_name("NV_BASIC"),
                        level: 9,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_SWORD"),
                        level: 10,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_BASH"),
                        level: 6,
                    },
                ],
            },
            Scenarii {
                expected_allocated_points: 85,
                skills: vec![
                    KnownSkill {
                        value: SkillEnum::from_name("NV_BASIC"),
                        level: 9,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_SWORD"),
                        level: 10,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_FATALBLOW"),
                        level: 1,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_TWOHAND"),
                        level: 10,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_RECOVERY"),
                        level: 6,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_BASH"),
                        level: 7,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_PROVOKE"),
                        level: 5,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_MAGNUM"),
                        level: 10,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_ENDURE"),
                        level: 5,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("KN_SPEARMASTERY"),
                        level: 1,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("KN_PIERCE"),
                        level: 3,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("KN_TWOHANDQUICKEN"),
                        level: 8,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("KN_AUTOCOUNTER"),
                        level: 5,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("KN_RIDING"),
                        level: 1,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("KN_CAVALIERMASTERY"),
                        level: 5,
                    },
                ],
            },
        ];

        for scenarii in scenario {
            // Given
            let mut character = create_character();
            character.status.known_skills = scenarii.skills;
            // When
            let actual = context.character_service.get_allocated_skills_point(&character);
            // Then
            assert_eq!(actual, scenarii.expected_allocated_points);
        }
    }

    #[test]
    fn test_update_job_level_should_update_skill_point_when_leveling_up_or_down() {
        // Given
        let context = before_each(mocked_repository());
        struct Scenarii {
            source_level: u32,
            job: usize,
            target_level: u32,
            current_skill_point: u32,
            expected_skill_point: u32,
            skills: Vec<KnownSkill>,
        }
        let scenario = vec![
            Scenarii {
                source_level: 1,
                job: JobName::Novice.value(),
                target_level: 2,
                current_skill_point: 0,
                expected_skill_point: 1,
                skills: vec![],
            },
            Scenarii {
                source_level: 1,
                job: JobName::Novice.value(),
                target_level: 10,
                current_skill_point: 0,
                expected_skill_point: 9,
                skills: vec![],
            },
            Scenarii {
                source_level: 1,
                job: JobName::Novice.value(),
                target_level: 4,
                current_skill_point: 0,
                expected_skill_point: 3,
                skills: vec![],
            },
            Scenarii {
                source_level: 4,
                job: JobName::Novice.value(),
                target_level: 10,
                current_skill_point: 3,
                expected_skill_point: 9,
                skills: vec![KnownSkill {
                    value: SkillEnum::from_name("NV_BASIC"),
                    level: 3,
                }],
            },
            Scenarii {
                source_level: 40,
                job: JobName::Knight.value(),
                target_level: 41,
                current_skill_point: 80,
                expected_skill_point: 81,
                skills: vec![KnownSkill {
                    value: SkillEnum::from_name("NV_BASIC"),
                    level: 9,
                }],
            },
            Scenarii {
                source_level: 10,
                job: JobName::Novice.value(),
                target_level: 4,
                current_skill_point: 0,
                expected_skill_point: 3,
                skills: vec![KnownSkill {
                    value: SkillEnum::from_name("NV_BASIC"),
                    level: 9,
                }],
            },
            Scenarii {
                source_level: 10,
                job: JobName::Novice.value(),
                target_level: 4,
                current_skill_point: 2,
                expected_skill_point: 3,
                skills: vec![KnownSkill {
                    value: SkillEnum::from_name("NV_BASIC"),
                    level: 9,
                }],
            },
            Scenarii {
                source_level: 10,
                job: JobName::Novice.value(),
                target_level: 1,
                current_skill_point: 10,
                expected_skill_point: 0,
                skills: vec![KnownSkill {
                    value: SkillEnum::from_name("NV_BASIC"),
                    level: 9,
                }],
            },
        ];
        for scenarii in scenario {
            let mut character = create_character();
            character.status.job = scenarii.job as u32;
            character.status.job_level = scenarii.source_level;
            character.status.skill_point = scenarii.current_skill_point;
            character.status.known_skills = scenarii.skills;
            // When
            context
                .character_service
                .update_job_level(&mut character, Some(scenarii.target_level), None);
            // Then
            assert_eq!(
                character.status.skill_point, scenarii.expected_skill_point,
                "Expected character after job level change from {} to {}, to have {} skill points but got {}",
                scenarii.source_level, scenarii.target_level, scenarii.expected_skill_point, character.status.skill_point
            );
        }
    }

    #[test]
    fn test_get_skill_point_count_for_level() {
        // Given
        let context = before_each(mocked_repository());
        struct Scenarii {
            job: usize,
            job_level: u32,
            expected_skill_point_count: u8,
        }
        let scenario = vec![
            Scenarii {
                job: JobName::Novice.value(),
                job_level: 5,
                expected_skill_point_count: 4,
            },
            Scenarii {
                job: JobName::Novice.value(),
                job_level: 10,
                expected_skill_point_count: 9,
            },
            Scenarii {
                job: JobName::Archer.value(),
                job_level: 41,
                expected_skill_point_count: 9 + 40,
            },
            Scenarii {
                job: JobName::Archer.value(),
                job_level: 50,
                expected_skill_point_count: 9 + 49,
            },
            Scenarii {
                job: JobName::Hunter.value(),
                job_level: 50,
                expected_skill_point_count: 9 + 49 + 49,
            },
            Scenarii {
                job: JobName::Hunter.value(),
                job_level: 41,
                expected_skill_point_count: 9 + 49 + 40,
            },
            Scenarii {
                job: JobName::NoviceHigh.value(),
                job_level: 10,
                expected_skill_point_count: 9,
            },
            Scenarii {
                job: JobName::ArcherHigh.value(),
                job_level: 41,
                expected_skill_point_count: 9 + 40,
            },
            Scenarii {
                job: JobName::Sniper.value(),
                job_level: 70,
                expected_skill_point_count: 9 + 49 + 69,
            },
            Scenarii {
                job: JobName::Sniper.value(),
                job_level: 55,
                expected_skill_point_count: 9 + 49 + 54,
            },
        ];
        for scenarii in scenario {
            let mut character = create_character();
            character.status.job = scenarii.job as u32;
            character.status.job_level = scenarii.job_level;
            // When
            let skill_points = context.character_service.get_skill_point_count_for_level(&character);
            // Then
            assert_eq!(
                skill_points,
                scenarii.expected_skill_point_count,
                "Expected job {} at level {} to have {} skill points but got {}",
                JobName::from_value(scenarii.job).as_str(),
                scenarii.job_level,
                scenarii.expected_skill_point_count,
                skill_points
            );
        }
    }

    #[test]
    fn test_update_job_level_should_return_delta() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.job = JobName::Paladin.value() as u32;
        // When
        let delta = context.character_service.update_job_level(&mut character, Some(68), None);
        // Then
        assert_eq!(delta, 67);
    }

    #[test]
    fn test_change_job_should_update_in_memory() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        // When
        context.character_service.change_job(&mut character, JobName::Assassin, false);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(2, Duration::from_millis(200));
        assert_eq!(character.status.job, JobName::Assassin.value() as u32);
    }

    #[test]
    fn test_change_job_should_set_job_level_to_1_when_not_reset_skills() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.job_level = 49;
        character.status.skill_point = 10;
        // When
        context.character_service.change_job(&mut character, JobName::Assassin, false);
        // Then
        assert_eq!(character.status.job_level, 1);
        assert_eq!(character.status.skill_point, 10);
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(5, Duration::from_millis(200));
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(
                character.char_id,
                vec![SentPacket::with_count(PacketZcSkillInfoList::PACKET_ID, 1)]
            )
        );
    }

    #[test]
    fn test_change_job_should_reset_skills_and_reset_skill_level_when_should_reset_is_true() {
        // Given
        let mut context = before_each(mocked_repository());
        struct Scenarii {
            from_job: usize,
            to_job: usize,
            job_level: u32,
            expected_skill_point_count: u32,
            from_skill_point: u32,
        }
        let scenario = vec![
            Scenarii {
                from_job: JobName::Novice.value(),
                to_job: JobName::Archer.value(),
                job_level: 5,
                from_skill_point: 5,
                expected_skill_point_count: 9 + 4,
            },
            Scenarii {
                from_job: JobName::Novice.value(),
                to_job: JobName::Clown.value(),
                job_level: 5,
                from_skill_point: 5,
                expected_skill_point_count: 9 + 49 + 4,
            },
            Scenarii {
                from_job: JobName::Archer.value(),
                to_job: JobName::Clown.value(),
                job_level: 5,
                from_skill_point: 9 + 4,
                expected_skill_point_count: 9 + 49 + 4,
            },
            Scenarii {
                from_job: JobName::Clown.value(),
                to_job: JobName::Novice.value(),
                job_level: 5,
                from_skill_point: 9 + 49 + 4,
                expected_skill_point_count: 4,
            },
            Scenarii {
                from_job: JobName::Clown.value(),
                to_job: JobName::Archer.value(),
                job_level: 5,
                from_skill_point: 9 + 49 + 4,
                expected_skill_point_count: 9 + 4,
            },
            Scenarii {
                from_job: JobName::Clown.value(),
                to_job: JobName::LordKnight.value(),
                job_level: 5,
                from_skill_point: 9 + 49 + 4,
                expected_skill_point_count: 9 + 49 + 4,
            },
            Scenarii {
                from_job: JobName::Clown.value(),
                to_job: JobName::Archer.value(),
                job_level: 40,
                from_skill_point: 9 + 49 + 39,
                expected_skill_point_count: 9 + 39,
            },
        ];
        // When
        for scenarii in scenario {
            context.test_context.reset_increment_latch();
            let mut character = create_character();
            character.status.job = scenarii.from_job as u32;
            character.status.job_level = scenarii.job_level;
            character.status.skill_point = scenarii.from_skill_point;
            // When
            context
                .character_service
                .change_job(&mut character, JobName::from_value(scenarii.to_job), true);
            // Then
            assert_eq!(
                character.status.skill_point,
                scenarii.expected_skill_point_count,
                "Expected from job {} at level {} to job {} to have {} skill points but got {}",
                JobName::from_value(scenarii.from_job).as_str(),
                JobName::from_value(scenarii.to_job).as_str(),
                scenarii.job_level,
                scenarii.expected_skill_point_count,
                character.status.skill_point
            );
            context
                .test_context
                .increment_latch()
                .wait_expected_count_with_timeout(6, Duration::from_millis(200));
            assert_sent_persistence_event!(
                context,
                PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                    char_id: character.char_id,
                    db_column: "skill_point".to_string(),
                    value: character.status.skill_point,
                })
            );
            assert_sent_persistence_event!(
                context,
                PersistenceEvent::ResetSkills(ResetSkills {
                    char_id: character.char_id as i32,
                    skills: vec![],
                })
            );
            // Platinium skill are not reset
            assert_sent_packet_in_current_packetver!(
                context,
                NotificationExpectation::of_char(
                    character.char_id,
                    vec![SentPacket::with_count(PacketZcSkillInfoList::PACKET_ID, 1)]
                )
            );
        }
    }

    #[test]
    fn test_change_job_should_defer_db_update() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        // When
        context.character_service.change_job(&mut character, JobName::Assassin, false);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id,
                db_column: "class".to_string(),
                value: JobName::Assassin.value() as u32,
            })
        );
    }

    #[test]
    fn test_change_job_should_notify_sprite_change() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        // When
        context.character_service.change_job(&mut character, JobName::Assassin, false);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(2, Duration::from_millis(200));
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_fov(
                character.x,
                character.y,
                vec![SentPacket::with_id(PacketZcSpriteChange::PACKET_ID)]
            )
        );
    }

    #[test]
    fn test_load_units_in_fov_should_add_new_item_in_character_map_view() {
        // Given
        let _context = before_each(mocked_repository());

        // When

        // Then
    }

    #[test]
    fn load_units_in_fov_uses_configured_player_fov() {
        // Given
        let context = before_each(mocked_repository());
        let fov = GlobalConfigService::instance().config().game.player_fov;
        let mut observer = create_character();
        let mut at_limit = create_character();
        at_limit.char_id = observer.char_id + 1;
        at_limit.update_position(observer.x() + fov, observer.y());
        let mut beyond_limit = create_character();
        beyond_limit.char_id = observer.char_id + 2;
        beyond_limit.update_position(observer.x() + fov + 1, observer.y());
        let at_limit_item = at_limit.to_map_item();
        let beyond_limit_item = beyond_limit.to_map_item();
        let mut server_state = create_empty_server_state();
        let mut map_instance_state = create_empty_map_instance_state();
        for other in [at_limit, beyond_limit] {
            map_instance_state.map_items_mut().insert(other.char_id, other.to_map_item());
            server_state
                .insert_character(other)
                .unwrap_or_else(|_| panic!("character inserted"));
        }
        // When
        let view = map_instance_state.to_view();
        context
            .character_service
            .load_units_in_fov(&server_state, &mut observer, &view, &fov_grid_for(&server_state, &view, None));
        // Then
        assert_eq!(fov, 20);
        assert!(observer.map_view.contains(&at_limit_item));
        assert!(!observer.map_view.contains(&beyond_limit_item));
    }

    #[test]
    fn load_units_in_fov_reads_view() {
        // Given
        let context = before_each_with_latch(mocked_repository(), 1);
        let mut observer = create_character();
        observer.set_current_map("fovview".to_string(), 0);
        observer.update_position(90, 91);
        let instance = Arc::new(create_named_map_instance(
            "fovview",
            context.test_context.client_notification_sender(),
            Arc::new(TasksQueue::new()),
        ));
        instance.state_mut().insert_mob(create_mob(82322, "PORING"));
        instance.publish_view();
        instance.state_mut().insert_mob(create_mob(82323, "PORING"));
        let mut server_state = create_empty_server_state();
        server_state
            .map_instances_mut()
            .entry("fovview".to_string())
            .or_default()
            .push(instance.clone());
        // When
        context.character_service.load_units_in_fov(
            &server_state,
            &mut observer,
            &instance.view(),
            &fov_grid_for(&server_state, &instance.view(), Some(&instance)),
        );
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(500));
        assert!(observer.map_view.contains(&create_mob(82322, "PORING").to_map_item()));
        assert!(!observer.map_view.contains(&create_mob(82323, "PORING").to_map_item()));
        assert_eq!(context.test_context.received_notification().lock().unwrap().len(), 1);
    }

    #[test]
    fn fov_moving_mob_move_data_uses_next_step() {
        // Given
        let context = before_each_with_latch(mocked_repository(), 1);
        let mut observer = create_character();
        observer.set_current_map("fovmove".to_string(), 0);
        observer.update_position(90, 91);
        let instance = Arc::new(create_named_map_instance(
            "fovmove",
            context.test_context.client_notification_sender(),
            Arc::new(TasksQueue::new()),
        ));
        let mut mob = create_mob(82322, "PORING");
        let next_step = Position { x: 91, y: 90, dir: 0 };
        mob.movements = vec![Movement::new(next_step.x, next_step.y, 0), Movement::new(92, 90, 0)];
        let expected_move_data = mob.position().to_move_data(&next_step);
        instance.state_mut().insert_mob(mob);
        instance.publish_view();
        let mut server_state = create_empty_server_state();
        server_state
            .map_instances_mut()
            .entry("fovmove".to_string())
            .or_default()
            .push(instance.clone());
        // When
        context.character_service.load_units_in_fov(
            &server_state,
            &mut observer,
            &instance.view(),
            &fov_grid_for(&server_state, &instance.view(), Some(&instance)),
        );
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(500));
        let notifications = context.test_context.received_notification();
        let notifications = notifications.lock().unwrap();
        assert_eq!(notifications.len(), 1);
        let Notification::Char(notification) = &notifications[0] else {
            panic!("expected a character notification");
        };
        let mut expected = PacketZcNotifyMove::new();
        expected.set_gid(82322);
        expected.move_data = expected_move_data;
        expected.fill_raw();
        let expected_prefix = &expected.raw[..12];
        assert!(
            notification.serialized_packet().windows(12).any(|window| window == expected_prefix),
            "ZC_NOTIFY_MOVE with the next step move data not found"
        );
    }

    fn only_stand_entry_sent(context: &super::CharacterServiceTestContext) -> PacketZcNotifyStandEntry {
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(500));
        let notifications = context.test_context.received_notification();
        let notifications = notifications.lock().unwrap();
        assert_eq!(notifications.len(), 1);
        let packet = notifications[0].packet().unwrap();
        assert_eq!(packet.id(), PacketZcNotifyStandEntry::PACKET_ID);
        packet.as_any().downcast_ref::<PacketZcNotifyStandEntry>().unwrap().clone()
    }

    fn character_with_looks() -> crate::server::state::character::Character {
        let mut character = create_character();
        character.sex = 1;
        character.x = 120;
        character.y = 130;
        character.dir = 3;
        let look = character.status.look.as_mut().unwrap();
        look.hair = 7;
        look.hair_color = 4;
        look.clothes_color = 2;
        character
    }

    #[test]
    fn test_character_join_map_effect_should_not_panic_when_headgear_has_no_view() {
        // Given
        let context = before_each_with_latch(mocked_repository(), 1);
        let mut character = character_with_looks();
        equip_item_from_id(&mut character, 2230);
        // When
        context.character_service.character_join_map_effect(&character);
        // Then
        let packet = only_stand_entry_sent(&context);
        assert_eq!(packet.accessory2, 0);
    }

    #[test]
    fn test_load_units_in_fov_should_not_panic_when_other_character_headgear_has_no_view() {
        // Given
        let context = before_each_with_latch(mocked_repository(), 1);
        let mut observer = create_character();
        let mut other = create_character();
        other.char_id = observer.char_id + 1;
        other.update_position(observer.x() + 1, observer.y());
        equip_item_from_id(&mut other, 5394);
        let mut server_state = create_empty_server_state();
        let mut map_instance_state = create_empty_map_instance_state();
        map_instance_state.map_items_mut().insert(other.char_id, other.to_map_item());
        server_state
            .insert_character(other)
            .unwrap_or_else(|_| panic!("character inserted"));
        // When
        let view = map_instance_state.to_view();
        context
            .character_service
            .load_units_in_fov(&server_state, &mut observer, &view, &fov_grid_for(&server_state, &view, None));
        // Then
        let packet = only_stand_entry_sent(&context);
        assert_eq!(packet.accessory, 0);
    }

    #[test]
    fn test_character_join_map_effect_should_send_standentry_0915() {
        // Given
        let context = before_each_with_latch(mocked_repository(), 1);
        let mut character = character_with_looks();
        equip_item_from_id(&mut character, 5001);
        // When
        context.character_service.character_join_map_effect(&character);
        // Then
        let packet = only_stand_entry_sent(&context);
        assert_eq!(packet.raw.len(), 74);
        assert_eq!(packet.packet_length, 74);
        assert_eq!(packet.objecttype, 0);
        assert_eq!(packet.gid, character.char_id);
        assert_eq!(packet.job, character.status.job as i16);
        assert_eq!(packet.clevel, character.status.base_level() as i16);
        assert_eq!(packet.speed, character.status.speed() as i16);
        assert_eq!(packet.pos_dir, Position { x: 120, y: 130, dir: 3 }.to_pos());
        assert_eq!(packet.head, 7);
        assert_eq!(packet.headpalette, 4);
        assert_eq!(packet.bodypalette, 2);
        assert_eq!(packet.accessory, 0);
        assert_eq!(packet.accessory3, 0);
        assert_eq!(packet.accessory2, 87);
        assert_eq!(packet.x_size, 5);
        assert_eq!(packet.y_size, 5);
        assert_eq!(packet.sex, 1);
    }

    #[test]
    fn test_join_map_and_fov_stand_entry_are_identical() {
        // Given
        let join_context = before_each_with_latch(mocked_repository(), 1);
        let fov_context = before_each_with_latch(mocked_repository(), 1);
        let mut character = character_with_looks();
        equip_item_from_id(&mut character, 5001);
        let mut observer = create_character();
        observer.char_id = character.char_id + 1;
        observer.update_position(character.x() + 1, character.y());
        let mut server_state = create_empty_server_state();
        let mut map_instance_state = create_empty_map_instance_state();
        map_instance_state
            .map_items_mut()
            .insert(character.char_id, character.to_map_item());
        // When
        join_context.character_service.character_join_map_effect(&character);
        server_state
            .insert_character(character)
            .unwrap_or_else(|_| panic!("character inserted"));
        let view = map_instance_state.to_view();
        fov_context
            .character_service
            .load_units_in_fov(&server_state, &mut observer, &view, &fov_grid_for(&server_state, &view, None));
        // Then
        let from_join = only_stand_entry_sent(&join_context);
        let from_fov = only_stand_entry_sent(&fov_context);
        assert_eq!(from_join.raw, from_fov.raw);
    }

    #[test]
    fn test_load_units_in_fov_should_remove_out_of_fov_item_from_character_map_view() {
        // Given
        let _context = before_each(mocked_repository());

        // When

        // Then
    }

    #[test]
    fn test_get_status_point_count_for_level() {
        // Given
        let context = before_each(mocked_repository());
        struct Scenarii<'a> {
            level: u16,
            job: &'a str,
            expected: u32,
        }
        let scenario = vec![
            Scenarii {
                level: 1,
                job: "Novice",
                expected: 48,
            },
            Scenarii {
                level: 63,
                job: "Thief",
                expected: 600,
            },
            Scenarii {
                level: 99,
                job: "Assassin",
                expected: 1273,
            },
            Scenarii {
                level: 1,
                job: "Novice High",
                expected: 100,
            },
            Scenarii {
                level: 63,
                job: "Archer High",
                expected: 652,
            },
            Scenarii {
                level: 99,
                job: "Clown",
                expected: 1325,
            },
        ];
        for scenarii in scenario {
            let mut character = create_character();
            character.status.job = JobName::from_string(scenarii.job).value() as u32;
            character.status.base_level = scenarii.level as u32;
            // When
            let status_point_count = context.character_service.get_status_point_count_for_level(&character);
            // Then
            assert_eq!(
                status_point_count, scenarii.expected,
                "Expected character of class {} at level {} to have {} status point but got {}",
                scenarii.job, scenarii.level, scenarii.expected, status_point_count
            );
        }
    }

    #[test]
    fn test_get_status_point_allocated() {
        // Given
        let context = before_each(mocked_repository());
        struct Scenarii<'a> {
            level: u16,
            job: &'a str,
            str: u16,
            agi: u16,
            dex: u16,
            int: u16,
            luk: u16,
            vit: u16,
            expected_allocated: u32,
        }
        let scenario = vec![
            Scenarii {
                level: 1,
                job: "Novice",
                str: 19,
                agi: 3,
                dex: 1,
                int: 1,
                luk: 1,
                vit: 1,
                expected_allocated: 48,
            },
            Scenarii {
                level: 63,
                job: "Thief",
                str: 31,
                agi: 77,
                dex: 33,
                int: 1,
                luk: 1,
                vit: 1,
                expected_allocated: 594,
            },
            Scenarii {
                level: 99,
                job: "Assassin",
                str: 85,
                agi: 99,
                dex: 44,
                int: 1,
                luk: 1,
                vit: 1,
                expected_allocated: 1266,
            },
            Scenarii {
                level: 1,
                job: "Novice High",
                str: 33,
                agi: 1,
                dex: 1,
                int: 1,
                luk: 1,
                vit: 1,
                expected_allocated: 100,
            },
            Scenarii {
                level: 63,
                job: "Archer High",
                str: 0,
                agi: 48,
                dex: 33,
                int: 1,
                luk: 1,
                vit: 54,
                expected_allocated: 503,
            },
            Scenarii {
                level: 99,
                job: "Clown",
                str: 1,
                agi: 1,
                dex: 99,
                int: 75,
                luk: 66,
                vit: 1,
                expected_allocated: 1324,
            },
        ];
        for scenarii in scenario {
            let mut character = create_character();
            character.status.job = JobName::from_string(scenarii.job).value() as u32;
            character.status.base_level = scenarii.level as u32;
            character.status.str = scenarii.str;
            character.status.agi = scenarii.agi;
            character.status.dex = scenarii.dex;
            character.status.int = scenarii.int;
            character.status.luk = scenarii.luk;
            character.status.vit = scenarii.vit;
            // When
            let status_point_count = context.character_service.get_spent_status_point(&character);
            // Then
            assert_eq!(
                status_point_count, scenarii.expected_allocated,
                "Expected character of class {} at level {} to have {} status point but got {}",
                scenarii.job, scenarii.level, scenarii.expected_allocated, status_point_count
            );
        }
    }

    #[test]
    fn test_calculate_status_point_delta_when_leveling_up_1_level_from_level_1() {
        // Given
        let context = before_each(mocked_repository());
        // When
        let result = context.character_service.calculate_status_point_delta(1, 2);
        // Then
        assert_eq!(result, 3);
    }

    #[test]
    fn test_calculate_status_point_delta_when_leveling_up_63_level_from_level_1() {
        // Given
        let context = before_each(mocked_repository());
        // When
        let result = context.character_service.calculate_status_point_delta(1, 63);
        // Then
        assert_eq!(result, 552);
    }

    #[test]
    fn test_calculate_status_point_delta_when_leveling_up_1_level_from_level_63() {
        // Given
        let context = before_each(mocked_repository());
        // When
        let result = context.character_service.calculate_status_point_delta(63, 64);
        // Then
        assert_eq!(result, 15);
    }

    #[test]
    fn test_calculate_status_point_delta_when_leveling_down_1_level_from_level_2() {
        // Given
        let context = before_each(mocked_repository());
        // When
        let result = context.character_service.calculate_status_point_delta(2, 1);
        // Then
        assert_eq!(result, -3);
    }

    #[test]
    fn test_calculate_status_point_delta_when_leveling_down_63_level_from_level_63() {
        // Given
        let context = before_each(mocked_repository());
        // When
        let result = context.character_service.calculate_status_point_delta(63, 1);
        // Then
        assert_eq!(result, -552);
    }

    #[test]
    fn test_reset_stats() {
        // Given
        let context = before_each(mocked_repository());
        struct Scenarii<'a> {
            level: u16,
            job: &'a str,
            str: u16,
            agi: u16,
            dex: u16,
            int: u16,
            luk: u16,
            vit: u16,
            status_point_expected: u32,
        }
        let scenario = vec![
            Scenarii {
                level: 1,
                job: "Novice",
                str: 19,
                agi: 3,
                dex: 0,
                int: 0,
                luk: 0,
                vit: 0,
                status_point_expected: 48,
            },
            Scenarii {
                level: 63,
                job: "Thief",
                str: 31,
                agi: 77,
                dex: 33,
                int: 0,
                luk: 0,
                vit: 0,
                status_point_expected: 600,
            },
            Scenarii {
                level: 99,
                job: "Assassin",
                str: 85,
                agi: 99,
                dex: 44,
                int: 0,
                luk: 0,
                vit: 0,
                status_point_expected: 1273,
            },
            Scenarii {
                level: 1,
                job: "Novice High",
                str: 33,
                agi: 0,
                dex: 0,
                int: 0,
                luk: 0,
                vit: 0,
                status_point_expected: 100,
            },
            Scenarii {
                level: 63,
                job: "Archer High",
                str: 0,
                agi: 48,
                dex: 33,
                int: 0,
                luk: 0,
                vit: 54,
                status_point_expected: 652,
            },
            Scenarii {
                level: 99,
                job: "Clown",
                str: 0,
                agi: 0,
                dex: 99,
                int: 75,
                luk: 66,
                vit: 0,
                status_point_expected: 1325,
            },
        ];
        for scenarii in scenario {
            let mut character = create_character();
            character.status.job = JobName::from_string(scenarii.job).value() as u32;
            character.status.base_level = scenarii.level as u32;
            character.status.str = scenarii.str;
            character.status.agi = scenarii.agi;
            character.status.dex = scenarii.dex;
            character.status.int = scenarii.int;
            character.status.luk = scenarii.luk;
            character.status.vit = scenarii.vit;
            // When
            context.character_service.reset_stats(&mut character);
            let status_point_count = character.status.status_point;
            // Then
            assert_eq!(character.status.str, 1);
            assert_eq!(character.status.dex, 1);
            assert_eq!(character.status.agi, 1);
            assert_eq!(character.status.vit, 1);
            assert_eq!(character.status.int, 1);
            assert_eq!(character.status.luk, 1);
            assert_eq!(
                status_point_count, scenarii.status_point_expected,
                "Expected character of class {} at level {} to have {} status point after stats reset but got {}",
                scenarii.job, scenarii.level, scenarii.status_point_expected, status_point_count
            );
        }
    }

    #[test]
    fn test_should_reset_stats_should_return_true_when_character_has_more_status_point_allocated_than_available_for_its_level() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.base_level = 10;
        character.status.str = 99;
        character.status.vit = 99;
        // When
        let result = context.character_service.should_reset_stats(&mut character);
        // Then
        assert!(result);
    }

    #[test]
    fn test_should_reset_stats_should_return_false_when_character_has_less_status_point_allocated_than_available_for_its_level() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.base_level = 10;
        character.status.str = 9;
        character.status.vit = 9;
        character.status.agi = 9;
        // When
        let result = context.character_service.should_reset_stats(&mut character);
        // Then
        assert!(!result);
    }

    #[test]
    fn test_should_reset_skills() {
        // Given
        let context = before_each(mocked_repository());
        struct Scenarii {
            job: usize,
            job_level: u32,
            skill_points: u8,
            skills: Vec<KnownSkill>,
            expected: bool,
        }

        let scenario = vec![
            Scenarii {
                job: JobName::Novice.value(),
                job_level: 10,
                skill_points: 0,
                skills: vec![KnownSkill {
                    value: SkillEnum::from_name("NV_BASIC"),
                    level: 9,
                }],
                expected: false,
            },
            Scenarii {
                job: JobName::Novice.value(),
                job_level: 8,
                skill_points: 0,
                skills: vec![KnownSkill {
                    value: SkillEnum::from_name("NV_BASIC"),
                    level: 9,
                }],
                expected: true,
            },
            Scenarii {
                job: JobName::Novice.value(),
                job_level: 8,
                skill_points: 1,
                skills: vec![KnownSkill {
                    value: SkillEnum::from_name("NV_BASIC"),
                    level: 6,
                }],
                expected: false,
            },
            Scenarii {
                job: JobName::Swordsman.value(),
                job_level: 8,
                skill_points: 0,
                skills: vec![
                    KnownSkill {
                        value: SkillEnum::from_name("NV_BASIC"),
                        level: 9,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_SWORD"),
                        level: 7,
                    },
                ],
                expected: false,
            },
            Scenarii {
                job: JobName::Swordsman.value(),
                job_level: 8,
                skill_points: 2,
                skills: vec![
                    KnownSkill {
                        value: SkillEnum::from_name("NV_BASIC"),
                        level: 9,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_SWORD"),
                        level: 5,
                    },
                ],
                expected: false,
            },
            Scenarii {
                job: JobName::Swordsman.value(),
                job_level: 8,
                skill_points: 2,
                skills: vec![
                    KnownSkill {
                        value: SkillEnum::from_name("NV_BASIC"),
                        level: 9,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_SWORD"),
                        level: 7,
                    },
                ],
                expected: true,
            },
            Scenarii {
                job: JobName::Knight.value(),
                job_level: 8,
                skill_points: 0,
                skills: vec![
                    KnownSkill {
                        value: SkillEnum::from_name("NV_BASIC"),
                        level: 9,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_SWORD"),
                        level: 10,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_TWOHAND"),
                        level: 10,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_RECOVERY"),
                        level: 5,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_BASH"),
                        level: 7,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_PROVOKE"),
                        level: 5,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_MAGNUM"),
                        level: 5,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_ENDURE"),
                        level: 10,
                    },
                ],
                expected: false,
            },
            Scenarii {
                job: JobName::Knight.value(),
                job_level: 8,
                skill_points: 5,
                skills: vec![
                    KnownSkill {
                        value: SkillEnum::from_name("NV_BASIC"),
                        level: 9,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_SWORD"),
                        level: 10,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_TWOHAND"),
                        level: 10,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_RECOVERY"),
                        level: 5,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_BASH"),
                        level: 7,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_PROVOKE"),
                        level: 5,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_MAGNUM"),
                        level: 5,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_ENDURE"),
                        level: 10,
                    },
                ],
                expected: true,
            },
            Scenarii {
                job: JobName::Knight.value(),
                job_level: 1,
                skill_points: 0,
                skills: vec![
                    KnownSkill {
                        value: SkillEnum::from_name("NV_BASIC"),
                        level: 9,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_SWORD"),
                        level: 10,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_TWOHAND"),
                        level: 10,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_RECOVERY"),
                        level: 5,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_BASH"),
                        level: 7,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_PROVOKE"),
                        level: 5,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_MAGNUM"),
                        level: 10,
                    },
                    KnownSkill {
                        value: SkillEnum::from_name("SM_ENDURE"),
                        level: 5,
                    },
                ],
                expected: true,
            },
        ];

        for scenarii in scenario {
            // Given
            let mut character = create_character();
            character.status.job = scenarii.job as u32;
            character.status.job_level = scenarii.job_level;
            character.status.known_skills = scenarii.skills;
            character.status.skill_point = scenarii.skill_points as u32;
            // When
            let result = context.character_service.should_reset_skills(&mut character);
            // Then
            assert_eq!(
                result,
                scenarii.expected,
                "Expected should_reset_skills to be {} when job is {} and lvl {} with {} free skill points and {} allocated skill point",
                scenarii.expected,
                JobName::from_value(scenarii.job).as_str(),
                scenarii.job_level,
                scenarii.skill_points,
                context.character_service.get_allocated_skills_point(&character)
            );
        }
    }

    #[test]
    fn test_update_status_point_should_defer_update_in_db_and_send_packet() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        // When
        context.character_service.update_status_point(&mut character, 10);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(2, Duration::from_millis(200));
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id,
                db_column: "status_point".to_string(),
                value: 10,
            })
        );
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(character.char_id, vec![SentPacket::with_id(PacketZcParChange::PACKET_ID)])
        );
    }

    #[test]
    fn test_reset_stat_should_defer_update_in_db_and_send_packet() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        // When
        context.character_service.reset_stats(&mut character);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(8, Duration::from_millis(200));
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id,
                db_column: "status_point".to_string(),
                value: character.status.status_point,
            })
        );
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id,
                db_column: "str".to_string(),
                value: 1,
            })
        );
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id,
                db_column: "agi".to_string(),
                value: 1,
            })
        );
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id,
                db_column: "dex".to_string(),
                value: 1,
            })
        );
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id,
                db_column: "vit".to_string(),
                value: 1,
            })
        );
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id,
                db_column: "int".to_string(),
                value: 1,
            })
        );
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id,
                db_column: "luk".to_string(),
                value: 1,
            })
        );
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(character.char_id, vec![SentPacket::with_count(PacketZcParChange::PACKET_ID, 1)])
        );
        assert_task_queue_contains_event_at_tick!(
            context.server_task_queue,
            GameEvent::CharacterUpdateClientSideStats(character.char_id),
            0
        );
    }

    #[test]
    fn test_reset_skills_defer_update_in_db_and_send_packet() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.known_skills = vec![
            KnownSkill {
                value: SkillEnum::from_name("NV_BASIC"),
                level: 9,
            },
            KnownSkill {
                value: SkillEnum::from_name("SM_SWORD"),
                level: 10,
            },
            KnownSkill {
                value: SkillEnum::from_name("SM_FATALBLOW"),
                level: 1,
            }, // Platinium
            KnownSkill {
                value: SkillEnum::from_name("SM_TWOHAND"),
                level: 10,
            },
            KnownSkill {
                value: SkillEnum::from_name("SM_RECOVERY"),
                level: 5,
            },
            KnownSkill {
                value: SkillEnum::from_name("SM_BASH"),
                level: 7,
            },
            KnownSkill {
                value: SkillEnum::from_name("SM_PROVOKE"),
                level: 5,
            },
            KnownSkill {
                value: SkillEnum::from_name("SM_MAGNUM"),
                level: 10,
            },
            KnownSkill {
                value: SkillEnum::from_name("SM_ENDURE"),
                level: 5,
            },
            KnownSkill {
                value: SkillEnum::from_name("KN_SPEARMASTERY"),
                level: 1,
            },
            KnownSkill {
                value: SkillEnum::from_name("KN_PIERCE"),
                level: 3,
            },
            KnownSkill {
                value: SkillEnum::from_name("KN_TWOHANDQUICKEN"),
                level: 8,
            },
            KnownSkill {
                value: SkillEnum::from_name("KN_AUTOCOUNTER"),
                level: 5,
            },
            KnownSkill {
                value: SkillEnum::from_name("KN_RIDING"),
                level: 1,
            },
            KnownSkill {
                value: SkillEnum::from_name("KN_CAVALIERMASTERY"),
                level: 5,
            },
        ];
        let skills_to_reset: Vec<i32> = character
            .status
            .known_skills
            .iter()
            .filter(|s| s.value != SkillEnum::from_name("SM_FATALBLOW"))
            .map(|s| s.value.id() as i32)
            .collect();
        // When
        context.character_service.reset_skills(&mut character, true);
        // Then
        assert_eq!(character.status.skill_point, 84);
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(4, Duration::from_millis(200));
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id,
                db_column: "skill_point".to_string(),
                value: character.status.skill_point,
            })
        );
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::ResetSkills(ResetSkills {
                char_id: character.char_id as i32,
                skills: skills_to_reset,
            })
        );
        // Platinium skill are not reset
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(
                character.char_id,
                vec![SentPacket::with_count(PacketZcSkillInfoList::PACKET_ID, 1)]
            )
        );
    }

    #[test]
    fn test_allocate_status_point_allocate_status_point_to_stat() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.str = 1;
        character.status.int = 2;
        character.status.agi = 3;
        character.status.dex = 4;
        character.status.vit = 5;
        character.status.luk = 6;
        character.status.status_point = 1000;
        // When
        context
            .character_service
            .allocate_status_point(&mut character, StatusTypes::Str, 10);
        context
            .character_service
            .allocate_status_point(&mut character, StatusTypes::Int, 11);
        context
            .character_service
            .allocate_status_point(&mut character, StatusTypes::Agi, 12);
        context
            .character_service
            .allocate_status_point(&mut character, StatusTypes::Dex, 13);
        context
            .character_service
            .allocate_status_point(&mut character, StatusTypes::Vit, 14);
        context
            .character_service
            .allocate_status_point(&mut character, StatusTypes::Luk, 15);
        // Then
        assert_eq!(character.status.str, 11);
        assert_eq!(character.status.int, 13);
        assert_eq!(character.status.agi, 15);
        assert_eq!(character.status.dex, 17);
        assert_eq!(character.status.vit, 19);
        assert_eq!(character.status.luk, 21);
    }

    #[test]
    fn test_allocate_status_point_should_decrease_available_status_point() {
        // Given
        let context = before_each(mocked_repository());
        struct Scenarii {
            available_status_point: u32,
            initial_stat_level: u16,
            value_to_add: u16,
            expected_available_status_point: u32,
        }
        let scenario = vec![
            Scenarii {
                available_status_point: 3,
                initial_stat_level: 60,
                value_to_add: 10,
                expected_available_status_point: 3,
            },
            Scenarii {
                available_status_point: 14,
                initial_stat_level: 60,
                value_to_add: 2,
                expected_available_status_point: 0,
            },
            Scenarii {
                available_status_point: 7,
                initial_stat_level: 60,
                value_to_add: 1,
                expected_available_status_point: 0,
            },
            Scenarii {
                available_status_point: 14,
                initial_stat_level: 60,
                value_to_add: 3,
                expected_available_status_point: 14,
            },
            Scenarii {
                available_status_point: 23,
                initial_stat_level: 60,
                value_to_add: 3,
                expected_available_status_point: 1,
            },
            Scenarii {
                available_status_point: 22,
                initial_stat_level: 60,
                value_to_add: 10,
                expected_available_status_point: 22,
            },
        ];
        for scenarii in scenario {
            let mut character = create_character();
            character.status.str = scenarii.initial_stat_level;
            character.status.status_point = scenarii.available_status_point;
            // When
            context
                .character_service
                .allocate_status_point(&mut character, StatusTypes::Str, scenarii.value_to_add);
            // Then
            assert_eq!(character.status.status_point, scenarii.expected_available_status_point);
        }
    }

    #[test]
    fn test_allocate_status_point_should_ensure_enough_status_point_are_available() {
        // Given
        let context = before_each(mocked_repository());
        struct Scenarii {
            available_status_point: u32,
            initial_stat_level: u16,
            value_to_add: u16,
            expected_can_raise_stat: bool,
        }
        let scenario = vec![
            Scenarii {
                available_status_point: 0,
                initial_stat_level: 60,
                value_to_add: 10,
                expected_can_raise_stat: false,
            },
            Scenarii {
                available_status_point: 14,
                initial_stat_level: 60,
                value_to_add: 2,
                expected_can_raise_stat: true,
            },
            Scenarii {
                available_status_point: 7,
                initial_stat_level: 60,
                value_to_add: 1,
                expected_can_raise_stat: true,
            },
            Scenarii {
                available_status_point: 14,
                initial_stat_level: 60,
                value_to_add: 3,
                expected_can_raise_stat: false,
            },
            Scenarii {
                available_status_point: 22,
                initial_stat_level: 60,
                value_to_add: 3,
                expected_can_raise_stat: true,
            },
            Scenarii {
                available_status_point: 22,
                initial_stat_level: 60,
                value_to_add: 10,
                expected_can_raise_stat: false,
            },
        ];

        for scenarii in scenario {
            let mut character = create_character();
            character.status.str = scenarii.initial_stat_level;
            character.status.status_point = scenarii.available_status_point;
            // When
            context
                .character_service
                .allocate_status_point(&mut character, StatusTypes::Str, scenarii.value_to_add);
            // Then
            if scenarii.expected_can_raise_stat {
                assert_eq!(character.status.str, scenarii.initial_stat_level + scenarii.value_to_add);
            } else {
                assert_eq!(character.status.str, scenarii.initial_stat_level);
            }
        }
    }

    #[test]
    fn test_allocate_status_point_should_trigger_calculate_stat() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.str = 98;
        character.status.status_point = 1000;
        // When
        context.character_service.allocate_status_point(&mut character, StatusTypes::Str, 1);
        // Then
        assert_task_queue_contains_event_at_tick!(
            context.server_task_queue,
            GameEvent::CharacterUpdateClientSideStats(character.char_id),
            0
        );
    }

    #[test]
    fn test_allocate_status_point_cannot_exceed_max_stat_level_configured() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.str = 99;
        character.status.status_point = 1000;
        // When
        context.character_service.allocate_status_point(&mut character, StatusTypes::Str, 1);
        // Then
        assert_eq!(character.status.str, 99);
    }

    #[test]
    fn test_allocate_status_point_should_defer_stat_update_and_status_point_update_in_db() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.str = 98;
        character.status.status_point = 1000;
        // When
        context.character_service.allocate_status_point(&mut character, StatusTypes::Str, 1);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(2, Duration::from_millis(200));
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id,
                db_column: "status_point".to_string(),
                value: character.status.status_point,
            })
        );
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id,
                db_column: "str".to_string(),
                value: 99,
            })
        );
    }

    #[test]
    fn test_allocate_skill_point_should_put_point_on_skill_and_decrease_available_skill_point_trigger_skill_list_packet_send() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.job_level = 2;
        character.status.skill_point = 1;
        // When
        context.character_service.allocate_skill_point(&mut character, SkillEnum::NvBasic);
        // Then
        assert_eq!(
            character
                .status
                .known_skills
                .iter()
                .find(|s| matches!(s.value, SkillEnum::NvBasic))
                .unwrap()
                .level,
            1
        );
        assert_eq!(character.status.skill_point, 0);
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(4, Duration::from_millis(200));
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::IncreaseSkillLevel(IncreaseSkillLevel {
                char_id: character.char_id as i32,
                skill: SkillEnum::NvBasic,
                increment: 1,
            })
        );
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id as u32,
                db_column: "skill_point".to_string(),
                value: 0,
            })
        );
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(character.char_id, vec![SentPacket::with_count(PacketZcParChange::PACKET_ID, 1)])
        );
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(
                character.char_id,
                vec![SentPacket::with_count(PacketZcSkillInfoList::PACKET_ID, 1)]
            )
        );
    }

    #[test]
    fn test_allocate_skill_point_should_refresh_client_side_stats() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.job_level = 2;
        character.status.skill_point = 1;
        // When
        let result = context.character_service.allocate_skill_point(&mut character, SkillEnum::NvBasic);
        // Then
        assert!(result);
        assert_task_queue_contains_event_at_tick!(
            context.server_task_queue,
            GameEvent::CharacterUpdateClientSideStats(character.char_id),
            0
        );
    }

    #[test]
    fn test_allocate_non_archer_passive_refreshes_client_stats() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.job = JobName::Swordsman.value() as u32;
        character.status.job_level = 2;
        character.status.known_skills.push(KnownSkill {
            value: SkillEnum::NvBasic,
            level: 9,
        });
        character.status.skill_point = 1;
        // When
        let result = context.character_service.allocate_skill_point(&mut character, SkillEnum::SmSword);
        // Then
        assert!(result);
        assert_task_queue_contains_event_at_tick!(
            context.server_task_queue,
            GameEvent::CharacterUpdateClientSideStats(character.char_id),
            0
        );
    }

    #[test]
    fn test_allocate_skill_point_without_skill_point_should_not_refresh_client_side_stats() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.job_level = 2;
        character.status.skill_point = 0;
        // When
        let result = context.character_service.allocate_skill_point(&mut character, SkillEnum::NvBasic);
        // Then
        assert!(!result);
        assert_task_queue_does_not_contains_event!(
            context.server_task_queue,
            GameEvent::CharacterUpdateClientSideStats(character.char_id)
        );
    }

    #[test]
    fn test_reset_skills_should_refresh_client_side_stats() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.known_skills = vec![KnownSkill {
            value: SkillEnum::AcOwl,
            level: 10,
        }];
        // When
        context.character_service.reset_skills(&mut character, false);
        // Then
        assert_task_queue_contains_event_at_tick!(
            context.server_task_queue,
            GameEvent::CharacterUpdateClientSideStats(character.char_id),
            0
        );
    }

    #[test]
    fn test_reload_client_side_status_should_send_passive_dex_bonus() {
        // Given
        let baseline_context = before_each(mocked_repository());
        let mut character = create_character();
        baseline_context.character_service.reload_client_side_status(&character);
        let baseline_dex_bonus = sent_dex_plus_status(&baseline_context);
        let context = before_each(mocked_repository());
        character.status.known_skills.push(KnownSkill {
            value: SkillEnum::AcOwl,
            level: 10,
        });
        // When
        context.character_service.reload_client_side_status(&character);
        // Then
        assert_eq!(sent_dex_plus_status(&context), baseline_dex_bonus + 10);
    }

    fn sent_dex_plus_status(context: &crate::tests::character_service_tests::CharacterServiceTestContext) -> i32 {
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        let notifications = context.test_context.received_notification();
        let notifications = notifications.lock().unwrap();
        let Notification::Char(notification) = &notifications[0] else {
            panic!("expected a notification addressed to a single character");
        };
        let raw = notification.serialized_packet();
        let len = PacketZcStatusValues::BASE_LEN;
        let dex_packet = PacketZcStatusValues::from(&raw[2 * len..3 * len]).unwrap();
        assert_eq!(dex_packet.status_type, StatusTypes::Dex.value() as u32);
        dex_packet.plus_status
    }

    #[test]
    fn test_allocate_skill_point_should_ensure_enough_skill_point_are_available() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.job_level = 2;
        character.status.skill_point = 0;
        // When
        let result = context.character_service.allocate_skill_point(&mut character, SkillEnum::NvBasic);
        // Then
        assert!(!result);
    }

    #[test]
    fn test_allocate_skill_point_should_do_nothing_when_skill_is_not_available_in_tree() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.job_level = 2;
        character.status.skill_point = 1;
        // When
        let result = context.character_service.allocate_skill_point(&mut character, SkillEnum::SmBash);
        // Then
        assert!(!result);
    }

    #[test]
    fn allocate_skill_point_stops_at_max_level() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.job = JobName::Swordsman.value() as u32;
        character.status.job_level = 10;
        character.status.skill_point = 2;
        character.status.known_skills = vec![
            KnownSkill {
                value: SkillEnum::NvBasic,
                level: 9,
            },
            KnownSkill {
                value: SkillEnum::SmBash,
                level: 9,
            },
        ];
        assert!(context.character_service.allocate_skill_point(&mut character, SkillEnum::SmBash));
        assert_eq!(character.status.skill_point, 1);
        // When
        let result = context.character_service.allocate_skill_point(&mut character, SkillEnum::SmBash);
        // Then
        assert!(!result);
        assert_eq!(character.status.skill_point, 1);
        assert_eq!(character.status.known_skills[1].level, 10);
        std::thread::sleep(Duration::from_millis(100));
        let increases = context
            .test_context
            .received_persistence_events()
            .lock()
            .unwrap()
            .iter()
            .filter(|event| matches!(event, PersistenceEvent::IncreaseSkillLevel(_)))
            .count();
        assert_eq!(increases, 1);
    }

    #[test]
    fn test_gain_exp_should_update_in_memory_defer_update_in_db_and_send_packet() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.base_exp = 10;
        character.status.base_level = 10;
        // When
        context.character_service.gain_base_exp(&mut character, 100);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(2, Duration::from_millis(200));
        assert_eq!(character.status.base_exp, 110);
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id,
                db_column: "base_exp".to_string(),
                value: character.status.base_exp,
            })
        );
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(character.char_id, vec![SentPacket::with_count(PacketZcParChange::PACKET_ID, 1)])
        );
    }

    #[test]
    #[ignore]
    fn test_gain_exp_should_apply_rate_modifier() {
        // Given
        let context = before_each(mocked_repository());
        let mut config = GlobalConfigService::instance().config().clone();
        config.game.base_exp_rate = 10.0;
        unsafe {
            GlobalConfigService::instance_mut().set_config(config);
        }
        let mut character = create_character();
        character.status.base_exp = 10;
        character.status.base_level = 10;
        // When
        context.character_service.gain_base_exp(&mut character, 10);
        // Then
        assert_eq!(character.status.base_exp, 110);
        let mut config = GlobalConfigService::instance().config().clone();
        config.game.base_exp_rate = 1.0;
        unsafe {
            GlobalConfigService::instance_mut().set_config(config);
        }
    }

    #[test]
    fn test_gain_exp_should_level_up_when_character_exp_is_above_next_level_exp_requirement() {
        // Given
        let context = before_each(mocked_repository());
        struct Scenarii<'a> {
            level: u32,
            job: &'a str,
            exp: u32,
            gain_exp: u32,
            expected_level: u32,
            expected_exp: u32,
        }
        let scenario = vec![
            Scenarii {
                level: 1,
                job: "Novice",
                exp: 0,
                gain_exp: 4,
                expected_level: 1,
                expected_exp: 4,
            },
            Scenarii {
                level: 1,
                job: "Novice",
                exp: 0,
                gain_exp: 12,
                expected_level: 2,
                expected_exp: 3,
            },
            Scenarii {
                level: 21,
                job: "Novice",
                exp: 263,
                gain_exp: 9631,
                expected_level: 25,
                expected_exp: 1300,
            },
            Scenarii {
                level: 98,
                job: "Hunter",
                exp: 99999997,
                gain_exp: 9631,
                expected_level: 99,
                expected_exp: 0,
            },
            Scenarii {
                level: 99,
                job: "Hunter",
                exp: 0,
                gain_exp: 9631,
                expected_level: 99,
                expected_exp: 0,
            },
        ];
        for scenarii in scenario {
            let mut character = create_character();
            character.status.base_exp = scenarii.exp;
            character.status.base_level = scenarii.level;
            character.status.job = JobName::from_string(scenarii.job).value() as u32;
            // When
            context.character_service.gain_base_exp(&mut character, scenarii.gain_exp);
            // Then
            assert_eq!(
                character.status.base_level, scenarii.expected_level,
                "Expected {} from level {} to be level {} after gaining {} exp but got {}",
                scenarii.job, scenarii.level, scenarii.expected_level, scenarii.gain_exp, character.status.base_level
            );
            assert_eq!(
                character.status.base_exp, scenarii.expected_exp,
                "Expected {} at level {} to have {} exp after gaining {} exp but got {}",
                scenarii.job, character.status.base_level, scenarii.expected_exp, scenarii.gain_exp, character.status.base_exp
            );
        }
    }

    #[test]
    fn test_gain_job_exp_should_update_in_memory_defer_update_in_db_and_send_packet() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.job_exp = 10;
        character.status.job_level = 9;
        // When
        context.character_service.gain_job_exp(&mut character, 60);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(2, Duration::from_millis(200));
        assert_eq!(character.status.job_exp, 70);
        assert_sent_persistence_event!(
            context,
            PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate {
                char_id: character.char_id,
                db_column: "job_exp".to_string(),
                value: character.status.job_exp,
            })
        );
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(character.char_id, vec![SentPacket::with_count(PacketZcParChange::PACKET_ID, 1)])
        );
    }

    #[test]
    #[ignore]
    fn test_gain_job_exp_should_apply_rate_modifier() {
        // Given
        let context = before_each(mocked_repository());
        let mut config = GlobalConfigService::instance().config().clone();
        config.game.job_exp_rate = 5.0;
        unsafe {
            GlobalConfigService::instance_mut().set_config(config);
        }
        let mut character = create_character();
        character.status.job_exp = 10;
        character.status.job_level = 8;
        // When
        context.character_service.gain_job_exp(&mut character, 10);
        // Then
        assert_eq!(character.status.job_exp, 60);
        let mut config = GlobalConfigService::instance().config().clone();
        config.game.job_exp_rate = 1.0;
        unsafe {
            GlobalConfigService::instance_mut().set_config(config);
        }
    }

    #[test]
    fn test_gain_job_exp_should_job_level_up_when_character_exp_is_above_next_job_level_exp_requirement() {
        // Given
        let context = before_each(mocked_repository());
        struct Scenarii<'a> {
            job_level: u32,
            job: &'a str,
            job_exp: u32,
            gain_exp: u32,
            expected_job_level: u32,
            expected_job_exp: u32,
        }
        let scenario = vec![
            Scenarii {
                job_level: 1,
                job: "Novice",
                job_exp: 0,
                gain_exp: 4,
                expected_job_level: 1,
                expected_job_exp: 4,
            },
            Scenarii {
                job_level: 1,
                job: "Novice",
                job_exp: 0,
                gain_exp: 12,
                expected_job_level: 2,
                expected_job_exp: 2,
            },
            Scenarii {
                job_level: 21,
                job: "Archer",
                job_exp: 1125,
                gain_exp: 54411,
                expected_job_level: 27,
                expected_job_exp: 802,
            },
            Scenarii {
                job_level: 49,
                job: "Hunter",
                job_exp: 2083380,
                gain_exp: 169,
                expected_job_level: 50,
                expected_job_exp: 0,
            },
            Scenarii {
                job_level: 50,
                job: "Hunter",
                job_exp: 0,
                gain_exp: 9631,
                expected_job_level: 50,
                expected_job_exp: 0,
            },
        ];
        for scenarii in scenario {
            let mut character = create_character();
            character.status.job_exp = scenarii.job_exp;
            character.status.job_level = scenarii.job_level;
            character.status.job = JobName::from_string(scenarii.job).value() as u32;
            // When
            context.character_service.gain_job_exp(&mut character, scenarii.gain_exp);
            // Then
            assert_eq!(
                character.status.job_level, scenarii.expected_job_level,
                "Expected {} from job level {} to be job level {} after gaining {} exp but got {}",
                scenarii.job, scenarii.job_level, scenarii.expected_job_level, scenarii.gain_exp, character.status.job_level
            );
            assert_eq!(
                character.status.job_exp, scenarii.expected_job_exp,
                "Expected {} at job level {} to have {} job exp after gaining {} job exp but got {}",
                scenarii.job, character.status.job_level, scenarii.expected_job_exp, scenarii.gain_exp, character.status.job_exp
            );
        }
    }

    #[test]
    fn test_next_base_level_required_exp() {
        // Given
        let context = before_each(mocked_repository());
        struct Scenarii<'a> {
            level: u32,
            job: &'a str,
            required_exp: u32,
        }
        let scenario = vec![
            Scenarii {
                level: 1,
                job: "Novice",
                required_exp: 9,
            },
            Scenarii {
                level: 54,
                job: "Archer",
                required_exp: 178184,
            },
            Scenarii {
                level: 95,
                job: "Hunter",
                required_exp: 35658000,
            },
            Scenarii {
                level: 1,
                job: "Novice High",
                required_exp: 10,
            },
            Scenarii {
                level: 54,
                job: "Archer High",
                required_exp: 329640,
            },
            Scenarii {
                level: 95,
                job: "Sniper",
                required_exp: 106974000,
            },
            Scenarii {
                level: 98,
                job: "Sniper",
                required_exp: 343210000,
            },
        ];
        for scenarii in scenario {
            let mut character = create_character();
            character.status.base_level = scenarii.level;
            character.status.job = JobName::from_string(scenarii.job).value() as u32;
            // When
            let required_exp = context.character_service.next_base_level_required_exp(&character.status);
            // Then
            assert_eq!(
                required_exp, scenarii.required_exp,
                "Expected {} at level {} to need {} exp to reach next level but got {}",
                scenarii.job, scenarii.level, scenarii.required_exp, required_exp
            );
        }
    }

    #[test]
    fn test_next_job_level_required_exp() {
        // Given
        let context = before_each(mocked_repository());
        struct Scenarii<'a> {
            level: u32,
            job: &'a str,
            required_exp: u32,
        }
        let scenario = vec![
            Scenarii {
                level: 1,
                job: "Novice",
                required_exp: 10,
            },
            Scenarii {
                level: 34,
                job: "Archer",
                required_exp: 52417,
            },
            Scenarii {
                level: 45,
                job: "Hunter",
                required_exp: 1260955,
            },
            Scenarii {
                level: 1,
                job: "Novice High",
                required_exp: 11,
            },
            Scenarii {
                level: 34,
                job: "Archer High",
                required_exp: 131043,
            },
            Scenarii {
                level: 45,
                job: "Sniper",
                required_exp: 3782865,
            },
            Scenarii {
                level: 68,
                job: "Sniper",
                required_exp: 167071930,
            },
            Scenarii {
                level: 68,
                job: "Ninja",
                required_exp: 5123654,
            },
            Scenarii {
                level: 68,
                job: "Gunslinger",
                required_exp: 5123654,
            },
            Scenarii {
                level: 45,
                job: "Taekwon",
                required_exp: 2521910,
            },
            Scenarii {
                level: 45,
                job: "Soul Linker",
                required_exp: 2521910,
            },
        ];
        for scenarii in scenario {
            let mut character = create_character();
            character.status.job_level = scenarii.level;
            character.status.job = JobName::from_string(scenarii.job).value() as u32;
            // When
            let required_exp = context.character_service.next_job_level_required_exp(&character.status);
            // Then
            assert_eq!(
                required_exp, scenarii.required_exp,
                "Expected {} at job level {} to need {} exp to reach next level but got {}",
                scenarii.job, scenarii.level, scenarii.required_exp, required_exp
            );
        }
    }

    #[test]
    fn character_increase_stat_point_should_send_ack_packet() {
        // Given
        let context = before_each(mocked_repository());
        let mut character_state = create_character();
        // When
        context.character_service.character_increase_stat(
            &mut character_state,
            CharacterUpdateStat {
                char_id: 150000,
                stat_id: StatusTypes::Str.value() as u16,
                change_amount: 1,
            },
        );
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(3, Duration::from_millis(200));
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(
                character_state.char_id,
                vec![SentPacket::with_id(PacketZcStatusChangeAck::PACKET_ID)]
            )
        );
    }

    #[test]
    fn character_increase_stat_with_unknown_stat_id_does_not_panic() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.status_point = 100;
        let char_id = character.char_id;
        let before = (
            character.status.status_point,
            character.status.str,
            character.status.agi,
            character.status.vit,
            character.status.int,
            character.status.dex,
            character.status.luk,
        );
        // When
        context.character_service.character_increase_stat(
            &mut character,
            CharacterUpdateStat {
                char_id,
                stat_id: 200,
                change_amount: 1,
            },
        );
        // Then
        let after = (
            character.status.status_point,
            character.status.str,
            character.status.agi,
            character.status.vit,
            character.status.int,
            character.status.dex,
            character.status.luk,
        );
        assert_eq!(before, after);
    }

    #[test]
    fn allocate_status_point_rejects_non_base_stat_and_zero_amount() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.status_point = 100;
        let initial_str = character.status.str;
        // When
        let speed_result = context
            .character_service
            .allocate_status_point(&mut character, StatusTypes::Speed, 1);
        let zero_result = context.character_service.allocate_status_point(&mut character, StatusTypes::Str, 0);
        // Then
        assert!(!speed_result);
        assert!(!zero_result);
        assert_eq!(character.status.status_point, 100);
        assert_eq!(character.status.str, initial_str);
    }

    #[test]
    fn character_kill_monster_should_trigger_map_mob_drop_items_when_autoloot_disabled_and_reward_attacker_with_exp() {
        // Given
        let context = before_each(mocked_repository());
        let mut character_state = create_character();
        let task_queue = Arc::new(TasksQueue::new());
        let map_instance = create_empty_map_instance(context.test_context.client_notification_sender(), task_queue.clone());
        // When
        let char_id = character_state.char_id;
        character_state.status.base_exp = 10;
        character_state.status.base_level = 10;
        character_state.status.job_exp = 5;
        character_state.status.job_level = 9;
        context.character_service.character_kill_monster(
            &mut character_state,
            CharacterKillMonster {
                char_id,
                mob_id: 1001,
                mob_x: 54,
                mob_y: 54,
                map_instance_key: map_instance.key().clone(),
                mob_base_exp: 100,
                mob_job_exp: 60,
            },
            &map_instance,
        );
        // Then
        assert_task_queue_contains_event!(
            task_queue,
            MapEvent::MobDropItems(MobDropItems {
                owner_id: char_id,
                mob_id: 1001,
                mob_x: 54,
                mob_y: 54
            })
        );
        assert_eq!(character_state.status.base_exp, 110);
        assert_eq!(character_state.status.job_exp, 65);
    }

    #[test]
    fn character_hp_regen() {
        // Given
        let context = before_each(mocked_repository());
        let mut character_state = create_character();
        character_state.status.max_hp = 100;
        character_state.status.hp = 1;
        // When, Stand, last moved is before 6sec, should not regen
        character_state.last_moved_at = 8000;
        character_state.last_regen_hp_at = 1000;
        context.character_service.regen_hp(&mut character_state, 9000);
        assert_eq!(character_state.status.hp, 1);
        // When, Stand, last hp regen is before 6sec, should not regen
        character_state.last_moved_at = 1000;
        character_state.last_regen_hp_at = 8000;
        context.character_service.regen_hp(&mut character_state, 2000);
        assert_eq!(character_state.status.hp, 1);
        // When, Stand, last hp regen and last move is greater than 6sec, should regen
        character_state.last_moved_at = 8000;
        character_state.last_regen_hp_at = 8000;
        context.character_service.regen_hp(&mut character_state, 14200);
        assert_eq!(character_state.status.hp, 2);
        // When, Stand, last hp regen and last move is greater than 3sec, should not
        // regen
        character_state.status.hp = 1;
        character_state.last_moved_at = 8000;
        character_state.last_regen_hp_at = 8000;
        context.character_service.regen_hp(&mut character_state, 11200);
        assert_eq!(character_state.status.hp, 1);
        // When, Sit, last hp regen and last move is greater than 3sec, should regen
        character_state.status.hp = 1;
        character_state.transition_to_sitting();
        character_state.last_moved_at = 8000;
        character_state.last_regen_hp_at = 8000;
        context.character_service.regen_hp(&mut character_state, 11200);
        assert_eq!(character_state.status.hp, 2);
        // When, hp is already at max
        character_state.status.hp = 100;
        character_state.transition_to_sitting();
        character_state.last_moved_at = 8000;
        character_state.last_regen_hp_at = 8000;
        context.character_service.regen_hp(&mut character_state, 11200);
        assert_eq!(character_state.status.hp, 100);
    }

    #[test]
    fn character_sp_regen() {
        // Given
        let context = before_each(mocked_repository());
        let mut character_state = create_character();
        character_state.status.max_sp = 100;
        character_state.status.sp = 1;
        // When, Stand, last moved is before 8sec, should not regen
        character_state.last_moved_at = 8000;
        character_state.last_regen_sp_at = 1000;
        context.character_service.regen_sp(&mut character_state, 9000);
        assert_eq!(character_state.status.sp, 1);
        // When, Stand, last sp regen is before 8sec, should not regen
        character_state.last_moved_at = 1000;
        character_state.last_regen_sp_at = 8000;
        context.character_service.regen_sp(&mut character_state, 2000);
        assert_eq!(character_state.status.sp, 1);
        // When, Stand, last sp regen and last move is greater than 8sec, should regen
        character_state.last_moved_at = 8000;
        character_state.last_regen_sp_at = 8000;
        context.character_service.regen_sp(&mut character_state, 16200);
        assert_eq!(character_state.status.sp, 2);
        // When, Stand, last sp regen and last move is greater than 4sec, should not
        // regen
        character_state.status.sp = 1;
        character_state.last_moved_at = 8000;
        character_state.last_regen_sp_at = 8000;
        context.character_service.regen_sp(&mut character_state, 12200);
        assert_eq!(character_state.status.sp, 1);
        // When, Sit, last sp regen and last move is greater than 4sec, should regen
        character_state.status.sp = 1;
        character_state.transition_to_sitting();
        character_state.last_moved_at = 8000;
        character_state.last_regen_sp_at = 8000;
        context.character_service.regen_sp(&mut character_state, 12200);
        assert_eq!(character_state.status.sp, 2);
        // When, sp is already at max
        character_state.status.sp = 100;
        character_state.transition_to_sitting();
        character_state.last_moved_at = 8000;
        character_state.last_regen_sp_at = 8000;
        context.character_service.regen_sp(&mut character_state, 12200);
        assert_eq!(character_state.status.sp, 100);
    }

    #[test]
    fn character_hp_regen_skipped_when_dead() {
        let context = before_each(mocked_repository());
        let mut character_state = create_character();
        character_state.status.max_hp = 100;
        character_state.status.hp = 0;
        character_state.transition_to_dead();
        character_state.last_moved_at = 8000;
        character_state.last_regen_hp_at = 8000;
        context.character_service.regen_hp(&mut character_state, 14200);
        assert_eq!(character_state.status.hp, 0);
        assert_eq!(character_state.last_regen_hp_at, 8000);
    }

    #[test]
    fn character_sp_regen_skipped_when_dead() {
        let context = before_each(mocked_repository());
        let mut character_state = create_character();
        character_state.status.max_sp = 100;
        character_state.status.sp = 1;
        character_state.transition_to_dead();
        character_state.last_moved_at = 8000;
        character_state.last_regen_sp_at = 8000;
        context.character_service.regen_sp(&mut character_state, 16200);
        assert_eq!(character_state.status.sp, 1);
        assert_eq!(character_state.last_regen_sp_at, 8000);
    }

    #[test]
    fn character_hp_regen_skipped_when_hp_zero() {
        let context = before_each(mocked_repository());
        let mut character_state = create_character();
        character_state.status.max_hp = 100;
        character_state.status.hp = 0;
        character_state.last_moved_at = 8000;
        character_state.last_regen_hp_at = 8000;
        context.character_service.regen_hp(&mut character_state, 14200);
        assert_eq!(character_state.status.hp, 0);
    }

    #[test]
    fn character_hp_regen_resumes_after_resurrect() {
        let context = before_each(mocked_repository());
        let mut character_state = create_character();
        character_state.status.max_hp = 100;
        character_state.status.hp = 0;
        character_state.transition_to_dead();
        character_state.last_moved_at = 8000;
        character_state.last_regen_hp_at = 8000;
        context.character_service.regen_hp(&mut character_state, 14200);
        assert_eq!(character_state.status.hp, 0);
        character_state.action = crate::server::state::character::CharacterAction::Idle;
        character_state.status.hp = 1;
        context.character_service.regen_hp(&mut character_state, 14200);
        assert_eq!(character_state.status.hp, 2);
    }

    #[test]
    fn test_regen_never_exceeds_max_hp_and_sp() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.vit = 10;
        character.status.int = 12;
        let snapshot = StatusService::instance().to_snapshot(&character.status);
        let (max_hp, max_sp) = (snapshot.max_hp(), snapshot.max_sp());
        character.status.hp = max_hp - 1;
        character.status.sp = max_sp - 1;
        character.last_moved_at = 1000;
        character.last_regen_hp_at = 1000;
        character.last_regen_sp_at = 1000;
        // When
        context.character_service.regen_hp(&mut character, 20000);
        context.character_service.regen_sp(&mut character, 20000);
        // Then
        assert_eq!(character.status.hp, max_hp);
        assert_eq!(character.status.sp, max_sp);
        let par_changes = sent_par_changes(&context, character.char_id);
        assert_eq!(values_of(&par_changes, StatusTypes::Hp), vec![max_hp as i32]);
        assert_eq!(values_of(&par_changes, StatusTypes::Sp), vec![max_sp as i32]);
    }

    #[test]
    fn test_regen_with_flat_max_hp_bonus_adds_only_regen() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.hp = 100;
        character.status.temporary_bonuses.add(TemporaryStatusBonus::with_duration(
            BonusType::Maxhp(500),
            StatusBonusFlag::Default.as_flag(),
            0,
            10000,
            SkillEnum::AlBlessing.id() as u16,
        ));
        let snapshot = StatusService::instance().to_snapshot(&character.status);
        let regen = StatusService::instance().character_regen_hp(&snapshot);
        character.last_moved_at = 1000;
        character.last_regen_hp_at = 1000;
        // When
        context.character_service.regen_hp(&mut character, 20000);
        // Then
        assert_eq!(character.status.hp, 100 + regen);
    }

    fn sample_camera_view() -> CameraView {
        CameraView {
            outdoor_yaw: -18000,
            outdoor_pitch: 3500,
            outdoor_distance: 34567,
            indoor_yaw: 9000,
            indoor_pitch: -2750,
            indoor_distance: 1500,
        }
    }

    #[test]
    fn camera_view_update_sets_state_and_persists() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        let view = sample_camera_view();
        // When
        context.character_service.update_camera_view(&mut character, view);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        assert_eq!(character.camera_view, Some(view));
        let persisted = context.test_context.received_persistence_events();
        let persisted = persisted.lock().unwrap();
        let saves: Vec<_> = persisted
            .iter()
            .filter(|event| matches!(event, PersistenceEvent::SaveCameraView { .. }))
            .collect();
        assert_eq!(
            saves,
            vec![&PersistenceEvent::SaveCameraView {
                char_id: character.char_id,
                view
            }]
        );
    }

    #[test]
    fn reload_camera_view_sends_packet() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        let view = sample_camera_view();
        character.camera_view = Some(view);
        // When
        context.character_service.reload_client_side_camera_view(&character);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        let notifications = context.test_context.received_notification();
        let notifications = notifications.lock().unwrap();
        assert_eq!(notifications.len(), 1);
        let Notification::Char(notification) = &notifications[0] else {
            panic!("expected a notification addressed to a single character");
        };
        assert_eq!(notification.char_id(), character.char_id);
        let packet = notifications[0].packet().unwrap();
        let packet = packet.as_any().downcast_ref::<PacketZcCameraView>().unwrap();
        assert_eq!(
            CameraView {
                outdoor_yaw: packet.outdoor_yaw,
                outdoor_pitch: packet.outdoor_pitch,
                outdoor_distance: packet.outdoor_distance,
                indoor_yaw: packet.indoor_yaw,
                indoor_pitch: packet.indoor_pitch,
                indoor_distance: packet.indoor_distance,
            },
            view
        );
    }

    #[test]
    fn reload_camera_view_without_saved_view_sends_nothing() {
        // Given
        let context = before_each(mocked_repository());
        let character = create_character();
        assert_eq!(character.camera_view, None);
        // When
        context.character_service.reload_client_side_camera_view(&character);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(100));
        assert!(context.test_context.received_notification().lock().unwrap().is_empty());
    }

    fn sent_par_changes(context: &super::CharacterServiceTestContext, char_id: u32) -> Vec<(u16, i32)> {
        std::thread::sleep(Duration::from_millis(100));
        let notifications = context.test_context.received_notification();
        let notifications = notifications.lock().unwrap();
        notifications
            .iter()
            .filter(|notification| matches!(notification, Notification::Char(n) if n.char_id() == char_id))
            .flat_map(crate::tests::action_harness::split_packets)
            .filter_map(|packet| {
                packet
                    .as_any()
                    .downcast_ref::<PacketZcParChange>()
                    .map(|par_change| (par_change.var_id, par_change.count))
            })
            .collect()
    }

    fn values_of(par_changes: &[(u16, i32)], status_type: StatusTypes) -> Vec<i32> {
        par_changes
            .iter()
            .filter(|(var_id, _)| *var_id == status_type.value() as u16)
            .map(|(_, count)| *count)
            .collect()
    }

    #[test]
    fn test_reload_client_side_status_should_send_current_base_and_job_exp() {
        for (base_exp, job_exp) in [(1234, 56), (0, 0)] {
            // Given
            let context = before_each(mocked_repository());
            let mut character = create_character();
            character.status.base_exp = base_exp;
            character.status.job_exp = job_exp;
            // When
            context.character_service.reload_client_side_status(&character);
            // Then
            let par_changes = sent_par_changes(&context, character.char_id);
            assert_eq!(values_of(&par_changes, StatusTypes::BaseExp), vec![base_exp as i32]);
            assert_eq!(values_of(&par_changes, StatusTypes::JobExp), vec![job_exp as i32]);
            assert!(context.test_context.received_persistence_events().lock().unwrap().is_empty());
        }
    }

    #[test]
    fn test_update_job_level_should_send_next_job_exp_of_new_level() {
        for (job_level, delta) in [(1, 1), (5, -2)] {
            // Given
            let context = before_each(mocked_repository());
            let mut character = create_character();
            character.status.job = JobName::Novice.value() as u32;
            character.status.job_level = job_level;
            // When
            context.character_service.update_job_level(&mut character, None, Some(delta));
            // Then
            let expected_next_job_exp = context.character_service.next_job_level_required_exp(&character.status) as i32;
            let par_changes = sent_par_changes(&context, character.char_id);
            assert_eq!(character.status.job_level as i32, job_level as i32 + delta);
            assert_eq!(values_of(&par_changes, StatusTypes::NextJobExp), vec![expected_next_job_exp]);
            let persisted = context.test_context.received_persistence_events();
            let persisted = persisted.lock().unwrap();
            assert!(persisted.iter().all(|event| !matches!(
                event,
                PersistenceEvent::UpdateCharacterStatusU32(StatusUpdate { db_column, .. }) if db_column.contains("next")
            )));
        }
    }

    #[test]
    fn test_gain_job_exp_should_send_next_job_exp_when_job_level_up() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.job = JobName::Novice.value() as u32;
        character.status.job_level = 1;
        character.status.job_exp = 0;
        let level_1_requirement = context.character_service.next_job_level_required_exp(&character.status);
        // When
        context.character_service.gain_job_exp(&mut character, level_1_requirement + 1);
        // Then
        let par_changes = sent_par_changes(&context, character.char_id);
        let level_2_requirement = context.character_service.next_job_level_required_exp(&character.status) as i32;
        assert_eq!(values_of(&par_changes, StatusTypes::JobLevel), vec![2]);
        assert_eq!(values_of(&par_changes, StatusTypes::NextJobExp), vec![level_2_requirement]);
        assert_eq!(values_of(&par_changes, StatusTypes::JobExp), vec![1]);
    }
}

#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod act_start_time_tests {
    use std::time::Duration;

    use packets::packets::{Packet, PacketZcNotifyAct};
    use packets::parse_server_packet;

    use crate::server::model::events::client_notification::Notification;
    use crate::tests::character_service_tests::before_each;
    use crate::tests::common::character_helper::create_character;
    use crate::tests::common::mocked_repository;
    use crate::util::tick::get_tick_client;

    fn trailing_notify_act(context: &crate::tests::character_service_tests::CharacterServiceTestContext) -> PacketZcNotifyAct {
        let received = context.test_context.received_notification();
        let guard = received.lock().unwrap();
        let notification = guard
            .iter()
            .rev()
            .find(|notification| notification.packet().unwrap().id() == PacketZcNotifyAct::PACKET_ID)
            .expect("no notify act sent");
        cast!(notification.packet().unwrap(), PacketZcNotifyAct).clone()
    }

    #[test]
    fn test_sit_notify_act_should_carry_start_time() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        let tick_before_call = get_tick_client();
        // When
        context.character_service.sit(&mut character, 0);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(2, Duration::from_millis(200));
        let packet = trailing_notify_act(&context);
        assert_eq!(packet.gid, character.char_id);
        assert!(
            packet.start_time >= tick_before_call,
            "start_time {} < {}",
            packet.start_time,
            tick_before_call
        );
    }
}

#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod flinch_and_attack_order_tests {
    use std::time::Duration;

    use models::enums::EnumWithNumberValue;
    use models::enums::action::ActionType;
    use models::enums::client_effect_icon::ClientEffectIcon;
    use packets::packets::{Packet, PacketZcMsgStateChange, PacketZcNotifyAct, PacketZcStopMove};
    use packets::parse_server_packet;

    use crate::server::model::action::Damage;
    use crate::server::model::events::client_notification::Notification;
    use crate::server::model::events::game_event::CharacterAttack;
    use crate::server::model::movement::{Movable, Movement};
    use crate::server::state::character::CharacterAction;
    use crate::tests::character_service_tests::before_each;
    use crate::tests::common::character_helper::create_character;
    use crate::tests::common::mocked_repository;
    use crate::util::tick::get_tick;

    fn sent_stop_moves(context: &crate::tests::character_service_tests::CharacterServiceTestContext) -> Vec<(i16, i16)> {
        context
            .test_context
            .get_sent_packet(vec![PacketZcStopMove::PACKET_ID])
            .iter()
            .map(|packet| {
                let stop = packet.as_any().downcast_ref::<PacketZcStopMove>().unwrap();
                (stop.x_pos, stop.y_pos)
            })
            .collect()
    }

    fn walking_character(progress_percent: u128, tick: u128) -> crate::server::state::character::Character {
        let mut character = create_character();
        character.x = 10;
        character.y = 10;
        character.status.set_hp(100);
        let step_duration = 100;
        character.set_last_moved_at(tick - step_duration * progress_percent / 100);
        let next_step_at = character.last_moved_at + step_duration;
        character.movements = (11..=15)
            .rev()
            .map(|x| Movement::new(x, 10, next_step_at + (x as u128 - 11) * step_duration))
            .collect();
        character
    }

    fn damage_on(character: &crate::server::state::character::Character, damage: u32, tick: u128) -> Damage {
        Damage {
            target_id: character.char_id,
            attacker_id: 3000,
            damage,
            attacked_at: tick,
            damage_motion: 288,
        }
    }

    #[test]
    fn flinch_miss_keeps_walk() {
        // Given
        let context = before_each(mocked_repository());
        let tick = get_tick();
        let mut character = walking_character(10, tick);
        let damage = damage_on(&character, 0, tick);
        // When
        context.character_service.flinch_on_damage(&mut character, &damage, tick);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        assert!(character.is_moving());
        assert!(sent_stop_moves(&context).is_empty());
        assert_eq!(character.get_canmove_tick(), 0);
    }

    #[test]
    fn flinch_hit_stops_at_nearest_cell() {
        // Given
        let context = before_each(mocked_repository());
        let tick = get_tick();
        let mut character = walking_character(10, tick);
        let damage = damage_on(&character, 10, tick);
        // When
        context.character_service.flinch_on_damage(&mut character, &damage, tick);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(2, Duration::from_millis(200));
        assert_eq!((character.x(), character.y()), (10, 10));
        assert!(!character.is_moving());
        assert_eq!(sent_stop_moves(&context), vec![(10, 10)]);
    }

    #[test]
    fn flinch_hit_while_standing_sets_canmove_only() {
        // Given
        let context = before_each(mocked_repository());
        let tick = get_tick();
        let mut character = create_character();
        character.status.set_hp(100);
        let damage = damage_on(&character, 10, tick);
        // When
        context.character_service.flinch_on_damage(&mut character, &damage, tick);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        assert!(sent_stop_moves(&context).is_empty());
        assert_eq!(character.get_canmove_tick(), tick + 288);
        assert_eq!(character.status.hp(), 90);
    }

    #[test]
    fn flinch_attack_in_range_cancel_unchanged() {
        // Given
        let context = before_each(mocked_repository());
        let tick = get_tick();
        let mut character = walking_character(10, tick);
        // When
        context.character_service.cancel_movement(&mut character, tick);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        assert_eq!((character.x(), character.y()), (10, 10));
        assert!(!character.is_moving());
        assert_eq!(sent_stop_moves(&context), vec![(10, 10)]);
    }

    fn attack_request(requested_at: u128) -> CharacterAttack {
        CharacterAttack {
            char_id: 150000,
            target_id: 3000,
            repeat: true,
            requested_at,
        }
    }

    #[test]
    fn attack_request_stale_after_move_is_ignored() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = walking_character(10, get_tick());
        character.timing.set_last_move_request_tick(1000);
        // When
        context.character_service.handle_attack_request(&mut character, attack_request(990));
        // Then
        assert!(!character.is_attacking());
        assert!(character.is_moving());
    }

    #[test]
    fn attack_request_after_move_is_applied() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = walking_character(10, get_tick());
        character.timing.set_last_move_request_tick(1000);
        // When
        context
            .character_service
            .handle_attack_request(&mut character, attack_request(1010));
        // Then
        assert!(character.is_attacking());
        assert!(character.attack().repeat);
    }

    #[test]
    fn attack_request_same_tick_as_move_is_dropped() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.timing.set_last_move_request_tick(1000);
        // When
        context
            .character_service
            .handle_attack_request(&mut character, attack_request(1000));
        // Then
        assert!(!character.is_attacking());
    }

    #[test]
    fn attack_request_without_prior_move_is_applied() {
        // Given
        let context = before_each(mocked_repository());
        let mut character = create_character();
        assert_eq!(character.timing.get_last_move_request_tick(), 0);
        // When
        context.character_service.handle_attack_request(&mut character, attack_request(5));
        // Then
        assert!(character.is_attacking());
    }

    #[test]
    fn cancel_lockon_clears_repeat_attack() {
        // Given
        let mut character = create_character();
        character.request_attack(3000, true, 0);
        assert!(character.is_attacking());
        // When
        character.cancel_lockon();
        // Then
        assert!(!character.is_attacking());
        assert!(character.is_idle());
    }

    #[test]
    fn cancel_lockon_keeps_walk() {
        // Given
        let mut character = walking_character(10, get_tick());
        // When
        character.cancel_lockon();
        // Then
        assert!(character.is_moving());
        assert!(character.is_idle());
    }

    fn sitting_character(hp: u32) -> crate::server::state::character::Character {
        let mut character = create_character();
        character.status.set_hp(hp);
        character.action = CharacterAction::Sitting;
        character
    }

    fn stand_notifications(
        context: &crate::tests::character_service_tests::CharacterServiceTestContext,
    ) -> Vec<(PacketZcMsgStateChange, PacketZcNotifyAct)> {
        let received = context.test_context.received_notification();
        let guard = received.lock().unwrap();
        let state_changes = guard
            .iter()
            .filter(|notification| notification.packet().unwrap().id() == PacketZcMsgStateChange::PACKET_ID)
            .map(|notification| cast!(notification.packet().unwrap(), PacketZcMsgStateChange).clone());
        let acts = guard
            .iter()
            .filter(|notification| notification.packet().unwrap().id() == PacketZcNotifyAct::PACKET_ID)
            .map(|notification| cast!(notification.packet().unwrap(), PacketZcNotifyAct).clone());
        state_changes.zip(acts).collect()
    }

    #[test]
    fn flinch_hit_while_sitting_stands_up() {
        // Given
        let context = before_each(mocked_repository());
        let tick = get_tick();
        let mut character = sitting_character(100);
        let damage = damage_on(&character, 10, tick);
        // When
        context.character_service.flinch_on_damage(&mut character, &damage, tick);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(3, Duration::from_millis(200));
        assert!(character.is_idle());
        assert_eq!(character.status.hp(), 90);
        let stands = stand_notifications(&context);
        assert_eq!(stands.len(), 1);
        let (state_change, act) = &stands[0];
        assert_eq!(state_change.index, ClientEffectIcon::Sit as i16);
        assert!(!state_change.state);
        assert_eq!(act.action, ActionType::Stand.value() as u8);
    }

    #[test]
    fn flinch_miss_while_sitting_keeps_sitting() {
        // Given
        let context = before_each(mocked_repository());
        let tick = get_tick();
        let mut character = sitting_character(100);
        let damage = damage_on(&character, 0, tick);
        // When
        context.character_service.flinch_on_damage(&mut character, &damage, tick);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        assert!(character.is_sitting());
        assert!(stand_notifications(&context).is_empty());
    }

    #[test]
    fn attack_after_hit_while_sitting_starts_attack() {
        // Given
        let context = before_each(mocked_repository());
        let tick = get_tick();
        let mut character = sitting_character(100);
        let damage = damage_on(&character, 10, tick);
        context.character_service.flinch_on_damage(&mut character, &damage, tick);
        // When
        character.request_attack(3000, true, 0);
        // Then
        assert!(character.is_attacking());
    }

    #[test]
    fn flinch_lethal_hit_while_sitting_stands_and_reports_death() {
        // Given
        let context = before_each(mocked_repository());
        let tick = get_tick();
        let mut character = sitting_character(5);
        let damage = damage_on(&character, 10, tick);
        // When
        let died = context.character_service.flinch_on_damage(&mut character, &damage, tick);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(3, Duration::from_millis(200));
        assert!(died);
        assert_eq!(character.status.hp(), 0);
        let stands = stand_notifications(&context);
        assert_eq!(stands.len(), 1);
        assert_eq!(stands[0].1.action, ActionType::Stand.value() as u8);
    }

    #[test]
    fn flinch_hit_while_standing_sends_no_stand() {
        // Given
        let context = before_each(mocked_repository());
        let tick = get_tick();
        let mut character = create_character();
        character.status.set_hp(100);
        let damage = damage_on(&character, 10, tick);
        // When
        context.character_service.flinch_on_damage(&mut character, &damage, tick);
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        assert!(character.is_idle());
        assert!(stand_notifications(&context).is_empty());
    }

    #[test]
    fn sitting_character_rejects_move_request() {
        let character = sitting_character(100);
        assert!(!character.accepts_move_request());
    }

    #[test]
    fn active_character_accepts_move_request() {
        let idle = create_character();
        let mut moving = create_character();
        moving.movements = vec![Movement::new(11, 10, 100)];
        let mut attacking = create_character();
        attacking.request_attack(3000, true, 0);
        assert!(attacking.is_attacking());
        assert!(idle.accepts_move_request());
        assert!(moving.accepts_move_request());
        assert!(attacking.accepts_move_request());
    }

    #[test]
    fn dead_character_rejects_move_request() {
        let mut character = create_character();
        character.transition_to_dead();
        assert!(!character.accepts_move_request());
    }
}

#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod skill_range_resend_tests {
    use models::enums::EnumWithNumberValue;
    use models::enums::class::JobName;
    use models::enums::skill_enums::SkillEnum;
    use models::status::KnownSkill;
    use packets::packets::{Packet, PacketZcSkillInfoList};

    use crate::tests::action_harness::split_packets;
    use crate::tests::character_service_tests::{CharacterServiceTestContext, before_each};
    use crate::tests::common::character_helper::create_character;
    use crate::tests::common::mocked_repository;

    fn last_double_strafe_range(context: &CharacterServiceTestContext) -> i16 {
        std::thread::sleep(std::time::Duration::from_millis(60));
        let received = context.test_context.received_notification();
        let guard = received.lock().unwrap();
        guard
            .iter()
            .flat_map(split_packets)
            .filter_map(|packet| packet.as_any().downcast_ref::<PacketZcSkillInfoList>().cloned())
            .last()
            .expect("no skill list sent")
            .skill_list
            .iter()
            .find(|info| info.skid as u32 == SkillEnum::AcDouble.id())
            .expect("AC_DOUBLE missing from skill list")
            .attack_range
    }

    #[test]
    fn vulture_level_up_resends_bow_skill_range() {
        let context = before_each(mocked_repository());
        let mut character = create_character();
        character.status.job = JobName::Archer.value() as u32;
        character.status.job_level = 50;
        character.status.skill_point = 2;
        character.status.known_skills = vec![
            KnownSkill {
                value: SkillEnum::NvBasic,
                level: 9,
            },
            KnownSkill {
                value: SkillEnum::AcOwl,
                level: 3,
            },
            KnownSkill {
                value: SkillEnum::AcDouble,
                level: 1,
            },
            KnownSkill {
                value: SkillEnum::AcVulture,
                level: 1,
            },
        ];

        assert!(context.character_service.allocate_skill_point(&mut character, SkillEnum::AcVulture));
        assert_eq!(last_double_strafe_range(&context), 11);

        assert!(context.character_service.allocate_skill_point(&mut character, SkillEnum::AcVulture));
        assert_eq!(last_double_strafe_range(&context), 12);
    }
}
