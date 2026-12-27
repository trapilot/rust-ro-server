#![allow(dead_code)]

use crate::server::model::events::client_notification::Notification;
use crate::server::model::events::persistence_event::PersistenceEvent;
use crate::server::service::battle_service::{BattleResultMode, BattleService};
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::skill_service::SkillService;
use crate::server::service::status_service::StatusService;
use crate::tests::common;
use crate::tests::common::sync_helper::CountDownLatch;
use crate::tests::common::{TestContext, create_mpsc, test_script_vm};

#[cfg(test)]
mod server_effect_tests {
    use models::enums::skill::SkillType;
    use models::enums::skill_enums::SkillEnum;

    use crate::server::service::skill_service::SkillService;

    #[test]
    fn non_implemented_skill_types_have_no_server_effect() {
        let mut checked = 0;
        for id in 0..=u16::MAX as u32 {
            let Ok(skill_enum) = SkillEnum::try_from_value(id) else {
                continue;
            };
            let Some(skill) = skills::skill_enums::to_object(skill_enum, 1) else {
                continue;
            };
            if matches!(
                skill.skill_type(),
                SkillType::Interactive | SkillType::Performance | SkillType::Passive
            ) {
                checked += 1;
                assert!(
                    !SkillService::has_server_effect(skill.as_ref(), true),
                    "{skill_enum:?} on character"
                );
                assert!(!SkillService::has_server_effect(skill.as_ref(), false), "{skill_enum:?} on mob");
            }
        }
        assert!(checked > 80, "only {checked} skills checked");
    }
}

#[cfg(test)]
mod offensive_route_tests {
    use models::enums::EnumWithMaskValueU64;
    use models::enums::skill::SkillDamageFlags;
    use models::enums::skill_enums::SkillEnum;

    use crate::server::service::skill_service::{OffensiveRoute, SkillService};

    fn skill(skill: SkillEnum) -> Box<dyn skills::Skill> {
        skills::skill_enums::to_object(skill, 1).unwrap_or_else(|| panic!("no skill object {skill:?}"))
    }

    fn route(enum_value: SkillEnum) -> OffensiveRoute {
        SkillService::offensive_route(skill(enum_value).as_ref())
    }

    #[test]
    fn no_damage_flag_survives_deserialize() {
        assert_ne!(SkillDamageFlags::Nodamage.as_flag(), 0);
        assert!(skill(SkillEnum::MgStonecurse).is_no_damage());
        assert!(skill(SkillEnum::AlHeal).is_no_damage());
        assert!(!skill(SkillEnum::MgFirebolt).is_no_damage());
        assert!(!skill(SkillEnum::SmBash).is_no_damage());
    }

    #[test]
    fn offensive_route_table() {
        assert_eq!(route(SkillEnum::CgLongingfreedom), OffensiveRoute::SelfBuff);
        assert_eq!(
            route(SkillEnum::SmMagnum),
            OffensiveRoute::SelfArea {
                radius: 2,
                skip_center: false
            }
        );
        assert_eq!(
            route(SkillEnum::WzFrostnova),
            OffensiveRoute::SelfArea {
                radius: 2,
                skip_center: true
            }
        );
        assert_eq!(route(SkillEnum::SmBash), OffensiveRoute::SingleTarget);
        assert_eq!(route(SkillEnum::AlHeal), OffensiveRoute::Heal);
        for unsupported in [
            SkillEnum::MgSight,
            SkillEnum::RgRaid,
            SkillEnum::MoCombofinish,
            SkillEnum::CrGrandcross,
            SkillEnum::HwSouldrain,
            SkillEnum::TkDodge,
            SkillEnum::SmProvoke,
        ] {
            assert_eq!(route(unsupported), OffensiveRoute::Unsupported, "{unsupported:?}");
        }
    }
}

#[cfg(test)]
mod cost_tests {
    use models::enums::skill::UseSkillFailure;
    use models::enums::skill_enums::SkillEnum;
    use models::item::NormalInventoryItem;

    use crate::server::service::skill_service::SkillService;
    use crate::server::service::status_service::StatusService;
    use crate::tests::common::character_helper::{add_items_in_inventory, create_character};

    fn required(item_id: i32, amount: i16) -> NormalInventoryItem {
        NormalInventoryItem {
            item_id,
            amount,
            name_english: "Jellopy".to_string(),
        }
    }

    #[test]
    fn skill_cost_sums_duplicate_item_ids() {
        let duplicated = vec![required(717, 1); 5];
        assert_eq!(SkillService::aggregate_required(&duplicated), Some(vec![(717, 5)]));
        let overflowing = vec![required(717, i16::MAX), required(717, 1)];
        assert_eq!(SkillService::aggregate_required(&overflowing), None);

        crate::tests::common::before_all();
        let mut character = create_character();
        let fire = add_items_in_inventory(&mut character, "Fire_Bottle", 2);
        let acid = add_items_in_inventory(&mut character, "Acid_Bottle", 2);
        let skill = skills::skill_enums::to_object(SkillEnum::CrAciddemonstration, 1).unwrap();
        let snapshot = StatusService::instance().to_snapshot(&character.status);

        let mut cost = SkillService::consumable_cost(&character, skill.as_ref(), &snapshot).expect("both bottles are in the bag");

        cost.items.sort();
        let mut expected = vec![(fire, 1), (acid, 1)];
        expected.sort();
        assert_eq!(cost.items, expected);
        assert_eq!(cost.zeny, 0);

        let mut missing_type = create_character();
        add_items_in_inventory(&mut missing_type, "Fire_Bottle", 2);
        let snapshot = StatusService::instance().to_snapshot(&missing_type.status);
        assert_eq!(
            SkillService::consumable_cost(&missing_type, skill.as_ref(), &snapshot).err(),
            Some(UseSkillFailure::NeedItem)
        );
    }
}

#[cfg(test)]
mod range_tests {
    use models::enums::skill_enums::SkillEnum;
    use models::status::KnownSkill;

    use crate::server::service::skill_service::SkillService;
    use crate::tests::common::character_helper::create_character;

    fn skill(skill: SkillEnum) -> Box<dyn skills::Skill> {
        skills::skill_enums::to_object(skill, 1).unwrap_or_else(|| panic!("no skill object {skill:?}"))
    }

    fn range_with(known: &[(SkillEnum, u8)], skill_enum: SkillEnum) -> i32 {
        let mut character = create_character();
        character.status.known_skills = known.iter().map(|&(value, level)| KnownSkill { value, level }).collect();
        SkillService::effective_skill_range(&character, skill(skill_enum).as_ref())
    }

    #[test]
    fn snake_eye_extends_gun_skill_range() {
        assert_eq!(range_with(&[], SkillEnum::GsPiercingshot), 9);
        assert_eq!(range_with(&[(SkillEnum::GsSnakeeye, 2)], SkillEnum::GsPiercingshot), 11);
    }

    #[test]
    fn skill_range_is_capped_at_fourteen() {
        assert_eq!(range_with(&[], SkillEnum::HwGravitation), 14);
        assert_eq!(range_with(&[], SkillEnum::MoBodyrelocation), 14);
    }

    #[test]
    fn range_bonus_skill_comes_from_flags() {
        assert_eq!(skill(SkillEnum::AcDouble).range_bonus_skill(), Some(SkillEnum::AcVulture));
        assert_eq!(skill(SkillEnum::AcShower).range_bonus_skill(), Some(SkillEnum::AcVulture));
        assert_eq!(
            skill(SkillEnum::GsPiercingshot).range_bonus_skill(),
            Some(SkillEnum::GsSnakeeye)
        );
        assert_eq!(skill(SkillEnum::SmBash).range_bonus_skill(), None);
    }
}

pub struct SkillServiceTestContext {
    test_context: TestContext,
    skill_service: SkillService,
    skill_min_service: SkillService,
    skill_max_service: SkillService,
    pub status_service: &'static StatusService,
}

fn before_each() -> SkillServiceTestContext {
    before_each_with_latch(0)
}

fn before_each_with_latch(latch_size: usize) -> SkillServiceTestContext {
    common::before_all();
    let (client_notification_sender, client_notification_receiver) = create_mpsc::<Notification>();
    let (persistence_event_sender, persistence_event_receiver) = create_mpsc::<PersistenceEvent>();
    let count_down_latch = CountDownLatch::new(latch_size);
    StatusService::init(GlobalConfigService::instance(), test_script_vm());
    SkillServiceTestContext {
        test_context: TestContext::new(
            client_notification_sender.clone(),
            client_notification_receiver,
            persistence_event_sender.clone(),
            persistence_event_receiver,
            count_down_latch,
        ),
        skill_service: SkillService::new(
            client_notification_sender.clone(),
            persistence_event_sender.clone(),
            BattleService::new(
                client_notification_sender.clone(),
                StatusService::instance(),
                GlobalConfigService::instance(),
                BattleResultMode::Normal,
            ),
            StatusService::instance(),
            GlobalConfigService::instance(),
        ),
        skill_min_service: SkillService::new(
            client_notification_sender.clone(),
            persistence_event_sender.clone(),
            BattleService::new(
                client_notification_sender.clone(),
                StatusService::instance(),
                GlobalConfigService::instance(),
                BattleResultMode::TestMin,
            ),
            StatusService::instance(),
            GlobalConfigService::instance(),
        ),
        skill_max_service: SkillService::new(
            client_notification_sender.clone(),
            persistence_event_sender.clone(),
            BattleService::new(
                client_notification_sender.clone(),
                StatusService::instance(),
                GlobalConfigService::instance(),
                BattleResultMode::TestMax,
            ),
            StatusService::instance(),
            GlobalConfigService::instance(),
        ),
        status_service: StatusService::instance(),
    }
}

#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod tests {
    use std::collections::BTreeMap;
    use std::fs::File;
    use std::io::Write;
    use std::path::Path;
    use std::time::Duration;

    use models::enums::bonus::BonusType;
    use models::enums::class::JobName;
    use models::enums::skill::UseSkillFailure;
    use models::enums::skill_enums::SkillEnum;
    use models::enums::{EnumWithNumberValue, EnumWithStringValue};
    use models::status::{KnownSkill, Status};
    use models::status_bonus::{StatusBonus, StatusBonuses};
    use movement::position::Position;
    use packets::packets::{PacketZcAckToUseSkill, PacketZcActionFailure, PacketZcUseSkill, PacketZcUseSkillAck};
    use skills::Skill;

    use crate::server::model::map_item::{MapItemSnapshot, ToMapItem, ToMapItemSnapshot};
    use crate::tests::common;
    use crate::tests::common::assert_helper::*;
    use crate::tests::common::character_helper::{
        add_item_in_inventory, create_character, equip_item_from_id, equip_item_from_name, takeoff_weapon,
    };
    use crate::tests::common::mob_helper::create_mob;
    use crate::tests::skill_service_test::before_each;
    use crate::{GlobalConfigService, assert_sent_packet_in_current_packetver, assert_vec_equals, status_snapshot};

    #[test]
    fn start_use_skill_should_validate_sp_requirement() {
        // Given
        let mut context = before_each();
        let mut character = create_character();
        let mob_item_id = 82322;
        let mob = create_mob(mob_item_id, "PORING");
        let target = MapItemSnapshot {
            map_item: mob.to_map_item(),
            position: Position {
                x: character.x + 1,
                y: character.y + 1,
                dir: 0,
            },
        };
        let known_skill = KnownSkill {
            value: SkillEnum::SmBash,
            level: 10,
        };
        character.status.known_skills.push(known_skill);
        character.status.sp = 50;
        let character_status = status_snapshot!(context, character);
        // When
        context.skill_service.start_use_skill(
            &mut character,
            Some(target),
            character_status,
            Some(&mob.status),
            known_skill.value.id(),
            known_skill.level,
            0,
        );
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
                vec![SentPacket::with_count(PacketZcUseSkillAck::PACKET_ID, 1)]
            )
        );
        let packets = context.test_context.get_sent_packet(vec![PacketZcUseSkillAck::PACKET_ID]);
        let packet = cast!(packets[0], PacketZcUseSkillAck);
        assert_eq!(packet.skid as u32, known_skill.value.id());
        assert_eq!(packet.aid, character.char_id);
        assert_eq!(packet.target_id, mob_item_id);

        // Given
        character.status.sp = 10;
        context.test_context.reset_increment_latch();
        context.test_context.clear_sent_packet();
        let character_status = status_snapshot!(context, character);
        // When
        context.skill_service.start_use_skill(
            &mut character,
            Some(target),
            character_status,
            Some(&mob.status),
            known_skill.value.id(),
            known_skill.level,
            0,
        );
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(
                character.char_id,
                vec![SentPacket::with_count(PacketZcAckToUseSkill::PACKET_ID, 1)]
            )
        );
        let packets = context.test_context.get_sent_packet(vec![PacketZcAckToUseSkill::PACKET_ID]);
        let packet = cast!(packets[0], PacketZcAckToUseSkill);
        assert_eq!(packet.cause, UseSkillFailure::SpInsufficient.value() as u8);
    }

    fn status_with(
        context: &crate::tests::skill_service_test::SkillServiceTestContext,
        hp: u32,
        sp: u32,
    ) -> models::status::StatusSnapshot {
        let mut character = create_character();
        character.status.hp = hp;
        character.status.sp = sp;
        context.status_service.to_snapshot(&character.status)
    }

    #[test]
    fn fixed_sp_cost_accepts_exact_sp() {
        let context = before_each();
        let skill = skills::skill_enums::to_object(SkillEnum::TfHiding, 1).unwrap();
        assert_eq!(skill.validate_sp(&status_with(&context, 100, 10)), Ok(10));
    }

    #[test]
    fn fixed_sp_cost_rejects_less_sp() {
        let context = before_each();
        let skill = skills::skill_enums::to_object(SkillEnum::TfHiding, 1).unwrap();
        assert_eq!(skill.validate_sp(&status_with(&context, 100, 9)), Err(()));
    }

    #[test]
    fn per_level_sp_cost_accepts_exact_sp() {
        let context = before_each();
        let skill = skills::skill_enums::to_object(SkillEnum::SmBash, 10).unwrap();
        let cost = skill.validate_sp(&status_with(&context, 100, 1000)).unwrap();
        assert_eq!(skill.validate_sp(&status_with(&context, 100, cost)), Ok(cost));
        assert_eq!(skill.validate_sp(&status_with(&context, 100, cost - 1)), Err(()));
    }

    #[test]
    fn per_level_hp_cost_requires_more_than_cost() {
        let context = before_each();
        let skill = skills::skill_enums::to_object(SkillEnum::SmMagnum, 1).unwrap();
        assert_eq!(skill.validate_hp(&status_with(&context, 20, 100)), Err(()));
        assert_eq!(skill.validate_hp(&status_with(&context, 21, 100)), Ok(20));
    }

    #[test]
    fn fixed_hp_cost_requires_more_than_cost() {
        let context = before_each();
        let skill = skills::skill_enums::to_object(SkillEnum::AlIncagi, 1).unwrap();
        assert_eq!(skill.validate_hp(&status_with(&context, 15, 100)), Err(()));
        assert_eq!(skill.validate_hp(&status_with(&context, 16, 100)), Ok(15));
    }

    #[test]
    fn start_use_skill_accepts_sp_equal_to_fixed_cost() {
        let mut context = before_each();
        let mut character = create_character();
        let known_skill = KnownSkill {
            value: SkillEnum::AcDouble,
            level: 1,
        };
        character.status.known_skills.push(known_skill);
        character.status.sp = 12;
        let _arrow_inventory_item_index = equip_item_from_name(&mut character, "Arrow");
        let _bow_inventory_item_index = equip_item_from_name(&mut character, "Bow");
        let mob_item_id = 82322;
        let mob = create_mob(mob_item_id, "PORING");
        let target = MapItemSnapshot {
            map_item: mob.to_map_item(),
            position: Position {
                x: character.x + 1,
                y: character.y + 1,
                dir: 0,
            },
        };
        let character_status = status_snapshot!(context, character);
        context.skill_service.start_use_skill(
            &mut character,
            Some(target),
            character_status,
            Some(&mob.status),
            known_skill.value.id(),
            known_skill.level,
            0,
        );
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(2, Duration::from_millis(200));
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_fov(
                character.x,
                character.y,
                vec![SentPacket::with_count(PacketZcUseSkillAck::PACKET_ID, 1)]
            )
        );
        assert!(
            context
                .test_context
                .get_sent_packet(vec![PacketZcAckToUseSkill::PACKET_ID])
                .is_empty()
        );
    }

    #[test]
    fn start_use_skill_should_validate_hp_requirement() {
        // Given
        let mut context = before_each();
        let mut character = create_character();
        let known_skill = KnownSkill {
            value: SkillEnum::MoBalkyoung,
            level: 1,
        };
        character.status.known_skills.push(known_skill);
        character.status.hp = 50;
        character.status.sp = 50;
        let target = character.to_map_item_snapshot();
        let character_status = status_snapshot!(context, character);
        // When
        context.skill_service.start_use_skill(
            &mut character,
            Some(target),
            character_status,
            Some(character_status),
            known_skill.value.id(),
            known_skill.level,
            0,
        );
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
                vec![SentPacket::with_count(PacketZcUseSkillAck::PACKET_ID, 1)]
            )
        );
        let packets = context.test_context.get_sent_packet(vec![PacketZcUseSkillAck::PACKET_ID]);
        let packet = cast!(packets[0], PacketZcUseSkillAck);
        assert_eq!(packet.skid as u32, known_skill.value.id());
        assert_eq!(packet.aid, character.char_id);
        assert_eq!(packet.target_id, character.char_id);

        // Given
        character.status.hp = 10;
        context.test_context.reset_increment_latch();
        context.test_context.clear_sent_packet();
        let character_status = status_snapshot!(context, character);
        // When
        context.skill_service.start_use_skill(
            &mut character,
            Some(target),
            character_status,
            Some(character_status),
            known_skill.value.id(),
            known_skill.level,
            0,
        );
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(
                character.char_id,
                vec![SentPacket::with_count(PacketZcAckToUseSkill::PACKET_ID, 1)]
            )
        );
        let packets = context.test_context.get_sent_packet(vec![PacketZcAckToUseSkill::PACKET_ID]);
        let packet = cast!(packets[0], PacketZcAckToUseSkill);
        assert_eq!(packet.cause, UseSkillFailure::HpInsufficient.value() as u8);
    }

    #[test]
    fn start_use_skill_should_validate_ammo_requirement() {
        // Given
        let mut context = before_each();
        let mut character = create_character();
        let known_skill = KnownSkill {
            value: SkillEnum::AcDouble,
            level: 1,
        };
        character.status.known_skills.push(known_skill);
        character.status.sp = 50;
        let item_inventory = equip_item_from_name(&mut character, "Arrow");
        equip_item_from_name(&mut character, "Bow");
        let mob_item_id = 82322;
        let mob = create_mob(mob_item_id, "PORING");
        let target = MapItemSnapshot {
            map_item: mob.to_map_item(),
            position: Position {
                x: character.x + 1,
                y: character.y + 1,
                dir: 0,
            },
        };
        let character_status = status_snapshot!(context, character);
        // When
        context.skill_service.start_use_skill(
            &mut character,
            Some(target),
            character_status,
            Some(&mob.status),
            known_skill.value.id(),
            known_skill.level,
            0,
        );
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
                vec![SentPacket::with_count(PacketZcUseSkillAck::PACKET_ID, 1)]
            )
        );
        let packets = context.test_context.get_sent_packet(vec![PacketZcUseSkillAck::PACKET_ID]);
        let packet = cast!(packets[0], PacketZcUseSkillAck);
        assert_eq!(packet.skid as u32, known_skill.value.id());
        assert_eq!(packet.aid, character.char_id);
        assert_eq!(packet.target_id, mob_item_id);

        // Given
        context.test_context.reset_increment_latch();
        context.test_context.clear_sent_packet();
        character.takeoff_equip_item(item_inventory);
        let character_status = status_snapshot!(context, character);
        // When
        context.skill_service.start_use_skill(
            &mut character,
            Some(target),
            character_status,
            Some(&mob.status),
            known_skill.value.id(),
            known_skill.level,
            0,
        );
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(
                character.char_id,
                vec![SentPacket::with_count(PacketZcActionFailure::PACKET_ID, 1)]
            )
        );
    }

    #[test]
    fn start_use_skill_should_validate_skill_level_requirement() {}

    #[test]
    fn start_use_skill_should_validate_skill_assignment_requirement() {}

    #[test]
    fn start_use_skill_should_validate_zeny_requirement() {
        // Given
        let mut context = before_each();
        let mut character = create_character();
        let known_skill = KnownSkill {
            value: SkillEnum::McMammonite,
            level: 10,
        };
        character.status.known_skills.push(known_skill);
        character.status.sp = 50;
        character.status.zeny = 5000;
        equip_item_from_name(&mut character, "Axe");
        let mob_item_id = 82322;
        let mob = create_mob(mob_item_id, "PORING");
        let target = MapItemSnapshot {
            map_item: mob.to_map_item(),
            position: Position {
                x: character.x + 1,
                y: character.y + 1,
                dir: 0,
            },
        };
        let character_status = status_snapshot!(context, character);
        // When
        context.skill_service.start_use_skill(
            &mut character,
            Some(target),
            character_status,
            Some(&mob.status),
            known_skill.value.id(),
            known_skill.level,
            0,
        );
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
                vec![SentPacket::with_count(PacketZcUseSkillAck::PACKET_ID, 1)]
            )
        );
        let packets = context.test_context.get_sent_packet(vec![PacketZcUseSkillAck::PACKET_ID]);
        let packet = cast!(packets[0], PacketZcUseSkillAck);
        assert_eq!(packet.skid as u32, known_skill.value.id());
        assert_eq!(packet.aid, character.char_id);
        assert_eq!(packet.target_id, mob_item_id);

        // Given
        context.test_context.reset_increment_latch();
        context.test_context.clear_sent_packet();
        character.status.zeny = 500;
        let character_status = status_snapshot!(context, character);
        // When
        context.skill_service.start_use_skill(
            &mut character,
            Some(target),
            character_status,
            Some(&mob.status),
            known_skill.value.id(),
            known_skill.level,
            0,
        );
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(
                character.char_id,
                vec![SentPacket::with_count(PacketZcAckToUseSkill::PACKET_ID, 1)]
            )
        );
        let packets = context.test_context.get_sent_packet(vec![PacketZcAckToUseSkill::PACKET_ID]);
        let packet = cast!(packets[0], PacketZcAckToUseSkill);
        assert_eq!(packet.cause, UseSkillFailure::Money.value() as u8);
    }

    #[test]
    fn start_use_skill_should_validate_item_requirement() {
        // Given
        let mut context = before_each();
        let mut character = create_character();
        let known_skill = KnownSkill {
            value: SkillEnum::MgStonecurse,
            level: 1,
        };
        character.status.known_skills.push(known_skill);
        character.status.sp = 500;
        let item_in_inventory_index = add_item_in_inventory(&mut character, "Red_Gemstone");
        let mob_item_id = 82322;
        let mob = create_mob(mob_item_id, "PORING");
        let target = MapItemSnapshot {
            map_item: mob.to_map_item(),
            position: Position {
                x: character.x + 1,
                y: character.y + 1,
                dir: 0,
            },
        };
        let character_status = status_snapshot!(context, character);
        // When
        context.skill_service.start_use_skill(
            &mut character,
            Some(target),
            character_status,
            Some(&mob.status),
            known_skill.value.id(),
            known_skill.level,
            0,
        );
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
                vec![SentPacket::with_count(PacketZcUseSkillAck::PACKET_ID, 1)]
            )
        );
        let packets = context.test_context.get_sent_packet(vec![PacketZcUseSkillAck::PACKET_ID]);
        let packet = cast!(packets[0], PacketZcUseSkillAck);
        assert_eq!(packet.skid as u32, known_skill.value.id());
        assert_eq!(packet.aid, character.char_id);
        assert_eq!(packet.target_id, mob_item_id);

        // Given
        context.test_context.reset_increment_latch();
        context.test_context.clear_sent_packet();
        character.del_item_from_inventory(item_in_inventory_index, 1);
        let character_status = status_snapshot!(context, character);
        // When
        context.skill_service.start_use_skill(
            &mut character,
            Some(target),
            character_status,
            Some(&mob.status),
            known_skill.value.id(),
            known_skill.level,
            0,
        );
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(
                character.char_id,
                vec![SentPacket::with_count(PacketZcAckToUseSkill::PACKET_ID, 1)]
            )
        );
        let packets = context.test_context.get_sent_packet(vec![PacketZcAckToUseSkill::PACKET_ID]);
        let packet = cast!(packets[0], PacketZcAckToUseSkill);
        assert_eq!(packet.cause, UseSkillFailure::RedGemstone.value() as u8);
    }

    #[test]
    fn start_use_skill_should_validate_target_requirement() {}

    #[test]
    fn start_use_skill_should_validate_weapon_requirement() {
        // Given
        let mut context = before_each();
        let mut character = create_character();
        let known_skill = KnownSkill {
            value: SkillEnum::AcDouble,
            level: 1,
        };
        character.status.known_skills.push(known_skill);
        character.status.sp = 50;
        let _arrow_inventory_item_index = equip_item_from_name(&mut character, "Arrow");
        let bow_inventory_item_index = equip_item_from_name(&mut character, "Bow");
        let mob_item_id = 82322;
        let mob = create_mob(mob_item_id, "PORING");
        let target = MapItemSnapshot {
            map_item: mob.to_map_item(),
            position: Position {
                x: character.x + 1,
                y: character.y + 1,
                dir: 0,
            },
        };
        let character_status = status_snapshot!(context, character);
        // When
        context.skill_service.start_use_skill(
            &mut character,
            Some(target),
            character_status,
            Some(&mob.status),
            known_skill.value.id(),
            known_skill.level,
            0,
        );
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
                vec![SentPacket::with_count(PacketZcUseSkillAck::PACKET_ID, 1)]
            )
        );
        let packets = context.test_context.get_sent_packet(vec![PacketZcUseSkillAck::PACKET_ID]);
        let packet = cast!(packets[0], PacketZcUseSkillAck);
        assert_eq!(packet.skid as u32, known_skill.value.id());
        assert_eq!(packet.aid, character.char_id);
        assert_eq!(packet.target_id, mob_item_id);

        // Given
        context.test_context.reset_increment_latch();
        context.test_context.clear_sent_packet();
        character.takeoff_equip_item(bow_inventory_item_index);
        let character_status = status_snapshot!(context, character);
        // When
        context.skill_service.start_use_skill(
            &mut character,
            Some(target),
            character_status,
            Some(&mob.status),
            known_skill.value.id(),
            known_skill.level,
            0,
        );
        // Then
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        assert_sent_packet_in_current_packetver!(
            context,
            NotificationExpectation::of_char(
                character.char_id,
                vec![SentPacket::with_count(PacketZcAckToUseSkill::PACKET_ID, 1)]
            )
        );
        let packets = context.test_context.get_sent_packet(vec![PacketZcAckToUseSkill::PACKET_ID]);
        let packet = cast!(packets[0], PacketZcAckToUseSkill);
        assert_eq!(packet.cause, UseSkillFailure::ThisWeapon.value() as u8);
    }

    #[test]
    #[ignore = "not yet implemented"]
    fn start_use_skill_should_validate_range_requirement() {}

    #[test]
    #[ignore = "not yet implemented"]
    fn start_use_skill_should_consume_sp_on_success() {}

    #[test]
    #[ignore = "not yet implemented"]
    fn start_use_skill_should_consume_zeny_on_success() {}

    #[test]
    #[ignore = "not yet implemented"]
    fn start_use_skill_should_consume_item_on_success() {
        // freezing trap, acid demonstration, stone curse
    }

    #[test]
    fn use_skill_should_apply_bonuses() {
        // Given
        let mut context = before_each();
        let mut character = create_character();
        #[derive(Clone)]
        struct TestResult {
            skill: KnownSkill,
            expected_bonuses: StatusBonuses,
        }
        let scenario = vec![
            TestResult {
                skill: KnownSkill {
                    value: SkillEnum::AlBlessing,
                    level: 10,
                },
                expected_bonuses: StatusBonuses::new(vec![
                    StatusBonus::new(BonusType::Dex(110)),
                    StatusBonus::new(BonusType::Str(10)),
                    StatusBonus::new(BonusType::Int(10)),
                ]),
            },
            TestResult {
                skill: KnownSkill {
                    value: SkillEnum::AlIncagi,
                    level: 10,
                },
                expected_bonuses: StatusBonuses::new(vec![
                    StatusBonus::new(BonusType::Agi(12)),
                    StatusBonus::new(BonusType::SpeedPercentage(25)),
                ]),
            },
        ];
        let target = MapItemSnapshot {
            map_item: character.to_map_item(),
            position: Position {
                x: character.x,
                y: character.y,
                dir: 0,
            },
        };
        let baseline = status_snapshot!(context, character).clone();
        // When
        for scenarii in scenario {
            context.test_context.reset_increment_latch();
            context.test_context.clear_sent_packet();
            character.status.hp = 1000;
            character.status.sp = 1000;
            let source_status = status_snapshot!(context, character);
            let target_status = status_snapshot!(context, character);
            character.set_skill_in_use(Some(target.map_item.id()), 0, scenarii.skill.into());
            let skill_use_response =
                context
                    .skill_service
                    .do_use_skill(&mut character, Some(target.clone()), source_status, Some(&target_status), 1);
            // Then
            assert!(skill_use_response.is_some());
            let skill_use_response = skill_use_response.unwrap();
            context
                .test_context
                .increment_latch()
                .wait_expected_count_with_timeout(1, Duration::from_millis(200));
            character
                .status
                .temporary_bonuses
                .merge(skill_use_response.bonuses_to_target.clone());
            assert_vec_equals!(skill_use_response.bonuses_to_target.to_vec(), scenarii.expected_bonuses.into());
            assert_sent_packet_in_current_packetver!(
                context,
                NotificationExpectation::of_fov(
                    character.x,
                    character.y,
                    vec![SentPacket::with_count(PacketZcUseSkill::PACKET_ID, 1)]
                )
            );
        }
        let buffed = status_snapshot!(context, character);
        assert_eq!(buffed.bonus_dex(), baseline.bonus_dex() + 10);
        assert_eq!(buffed.bonus_str(), baseline.bonus_str() + 10);
        assert_eq!(buffed.bonus_int(), baseline.bonus_int() + 10);
        assert_eq!(buffed.bonus_agi(), baseline.bonus_agi() + 12);
    }

    #[test]
    fn test_support_skill_packet_carries_real_target() {
        // Given
        let mut context = before_each();
        let mut caster = create_character();
        let mut other = create_character();
        other.char_id = caster.char_id + 1;
        other.x = caster.x + 1;
        let other_target = MapItemSnapshot {
            map_item: other.to_map_item(),
            position: Position {
                x: other.x,
                y: other.y,
                dir: 0,
            },
        };
        let own_target = MapItemSnapshot {
            map_item: caster.to_map_item(),
            position: Position {
                x: caster.x,
                y: caster.y,
                dir: 0,
            },
        };
        let scenario = [
            (SkillEnum::AlIncagi, other_target, other.char_id),
            (SkillEnum::AcConcentration, own_target, caster.char_id),
        ];
        for (skill, target, expected_target_aid) in scenario {
            context.test_context.reset_increment_latch();
            context.test_context.clear_sent_packet();
            caster.status.sp = 1000;
            caster.status.hp = 1000;
            let source_status = status_snapshot!(context, caster).clone();
            caster.set_skill_in_use(Some(target.map_item.id()), 0, KnownSkill { value: skill, level: 10 }.into());
            // When
            let used = context
                .skill_service
                .do_use_skill(&mut caster, Some(target), &source_status, Some(&source_status), 1);
            // Then
            assert!(used.is_some());
            context
                .test_context
                .increment_latch()
                .wait_expected_count_with_timeout(1, Duration::from_millis(200));
            let packets = context.test_context.get_sent_packet(vec![PacketZcUseSkill::PACKET_ID]);
            let packet = cast!(packets[0], PacketZcUseSkill);
            assert_eq!(packet.target_aid, expected_target_aid, "{skill:?}");
            assert_eq!(packet.src_aid, caster.char_id);
        }
    }

    #[test]
    fn offensive_skill_calculate_damage() {
        // Given
        let context = before_each();
        let mut character = create_character();
        let fixture_file = "src/tests/common/fixtures/data/battle-all-skills-weapon-no-passives.json";
        let scenario = common::fixtures::battle_fixture::BattleFixture::load(fixture_file);
        let mut i = -1;
        #[derive(Clone)]
        struct TestResult {
            id: String,
            job: String,
            skill: String,
            weapon: String,
            passed: bool,
            comment: String,
            actual_min: Option<i32>,
            actual_max: Option<i32>,
            expected_min: Option<i32>,
            expected_max: Option<i32>,
        }
        let mut results: Vec<TestResult> = Vec::with_capacity(scenario.len());
        // When
        for scenarii in scenario.iter() {
            if scenarii.skill_to_use().skid() == 0 {
                // TODO basic attack
                continue;
            }
            i += 1;
            let mut character_status = Status::default();
            let job = JobName::from_string(scenarii.job().as_str());
            character_status.job = job.value() as u32;
            character_status.str = scenarii.base_str();
            character_status.agi = scenarii.base_agi();
            character_status.vit = scenarii.base_vit();
            character_status.dex = scenarii.base_dex();
            character_status.int = scenarii.base_int();
            character_status.luk = scenarii.base_luk();
            character_status.base_level = scenarii.base_level();
            character_status.job_level = scenarii.job_level();
            character_status.hp = scenarii.max_hp() as u32;
            character_status.sp = scenarii.max_sp() as u32;
            character.status = character_status;
            let item_id = scenarii.equipments().weapon().as_ref().unwrap().item_id();
            if item_id >= 0 {
                equip_item_from_id(&mut character, item_id as u32);
            } else {
                takeoff_weapon(&mut character);
            }
            if let Some(ammo) = scenarii.ammo() {
                equip_item_from_name(&mut character, ammo.as_str());
            }
            let target = create_mob(1, scenarii.target().to_uppercase().as_str());
            if let Some(skill) = skills::skill_enums::to_object(
                SkillEnum::from_id(scenarii.skill_to_use().skid()),
                scenarii.skill_to_use().level(),
            ) {
                let skill_config = GlobalConfigService::instance().get_skill_config(skill.id()).clone();
                if let Some(offensive_skill) = skill.as_offensive_skill() {
                    let min =
                        context
                            .skill_min_service
                            .calculate_damage(status_snapshot!(context, character), &target.status, offensive_skill);
                    let max =
                        context
                            .skill_max_service
                            .calculate_damage(status_snapshot!(context, character), &target.status, offensive_skill);

                    let assert_min = scenarii.min_dmg().max(1) - 1 <= min && min <= scenarii.min_dmg() + 1;
                    let assert_max = scenarii.max_dmg().max(1) - 1 <= max && max <= scenarii.max_dmg() + 1;
                    results.push(TestResult {
                        id: scenarii.id().clone(),
                        job: job.as_str().to_string(),
                        skill: skill_config.name,
                        weapon: if item_id >= 0 {
                            GlobalConfigService::instance().get_item(item_id).clone().name_aegis
                        } else {
                            "Unarmed".to_string()
                        },
                        passed: assert_min && assert_max,
                        comment: " ".to_string(),
                        actual_min: Some(min),
                        actual_max: Some(max),
                        expected_min: Some(scenarii.min_dmg()),
                        expected_max: Some(scenarii.max_dmg()),
                    })
                } else {
                    results.push(TestResult {
                        id: scenarii.id().clone(),
                        job: job.as_str().to_string(),
                        skill: skill_config.name,
                        weapon: if item_id >= 0 {
                            GlobalConfigService::instance().get_item(item_id).clone().name_aegis
                        } else {
                            "Unarmed".to_string()
                        },
                        passed: false,
                        comment: format!(
                            "Skill {} is not an offensive skill",
                            GlobalConfigService::instance().get_skill_config(skill.id()).name
                        ),
                        actual_min: None,
                        actual_max: None,
                        expected_min: None,
                        expected_max: None,
                    })
                }
            } else {
                results.push(TestResult {
                    id: scenarii.id().clone(),
                    job: job.as_str().to_string(),
                    skill: GlobalConfigService::instance()
                        .get_skill_config(scenarii.skill_to_use().skid())
                        .clone()
                        .name,
                    weapon: if item_id >= 0 {
                        GlobalConfigService::instance().get_item(item_id).clone().name_aegis
                    } else {
                        "Unarmed".to_string()
                    },
                    passed: false,
                    comment: format!(
                        "Skill {} was not found",
                        GlobalConfigService::instance()
                            .get_skill_config(scenarii.skill_to_use().skid())
                            .name
                    ),
                    actual_min: None,
                    actual_max: None,
                    expected_min: None,
                    expected_max: None,
                });
            }
            // assert!(scenarii.min_dmg() - 1 <= min && min <=
            // scenarii.min_dmg() + 1, "Expected min damage to be {} but was {}
            // with skill {} and stats {:?}", scenarii.min_dmg(), min,
            // SkillEnum::from_id(scenarii.skill_to_use().skid()).to_name(),
            // scenarii); assert!(scenarii.max_dmg() - 1 <= max &&
            // max <= scenarii.max_dmg() + 1, "Expected max damage to be {} but
            // was {} with skill {} and stats {:?}", scenarii.max_dmg(), max,
            // SkillEnum::from_id(scenarii.skill_to_use().skid()).to_name(),
            // scenarii);
        }
        let path = Path::new("../docs/progress/offensive-skills-progress.md");
        let mut result_file = File::create(path).unwrap();
        result_file
            .write_all(
                format!(
                    "{}/{} tests passed, fixture file was [{}](/server/{})\n\n",
                    results.iter().filter(|r| r.passed).count(),
                    results.len(),
                    fixture_file,
                    fixture_file
                )
                .as_bytes(),
            )
            .unwrap();
        let mut result_per_jobs: BTreeMap<String, Vec<TestResult>> = BTreeMap::new();
        for result in results.iter() {
            if !result_per_jobs.contains_key(result.job.as_str()) {
                result_per_jobs.insert(result.job.as_str().to_string(), vec![]);
            }
            let job_result = result_per_jobs.get_mut(result.job.as_str()).unwrap();
            if let Some(existing_result) = job_result.iter_mut().find(|r| r.skill == result.skill) {
                existing_result.passed = existing_result.passed && result.passed;
            } else {
                job_result.push(result.clone());
            }
        }
        for (job, results) in result_per_jobs.iter() {
            result_file
                .write_all(
                    format!(
                        "# {} ({}/{})\n",
                        job,
                        results.iter().filter(|r| r.passed).count(),
                        results.len()
                    )
                    .as_bytes(),
                )
                .unwrap();
            result_file.write_all(b"|Skill|Passed|\n").unwrap();
            result_file.write_all(b"|-|-|\n").unwrap();
            for result in results.iter() {
                result_file
                    .write_all(format!("|{}|**{}**|\n", result.skill, result.passed).as_bytes())
                    .unwrap();
            }
        }

        result_file.write_all(b"# All results\n").unwrap();
        result_file
            .write_all(b"|Id|Job|Skill|Weapon|Passed|Comment|Min dmg (actual/expected)|Max dmg(actual/expected)|\n")
            .unwrap();
        result_file.write_all(b"|-|-|-|-|-|-|-|-|\n").unwrap();
        for result in results.iter() {
            result_file
                .write_all(
                    format!(
                        "|{}|{}|{}|{}|**{}**|{}|{}/{}|{}/{}|\n",
                        result.id,
                        result.job,
                        result.skill,
                        result.weapon,
                        if result.passed { "passed" } else { "failed" },
                        result.comment,
                        result.actual_min.map(|r| r.to_string()).unwrap_or(String::new()),
                        result.expected_min.map(|r| r.to_string()).unwrap_or(String::new()),
                        result.actual_max.map(|r| r.to_string()).unwrap_or(String::new()),
                        result.expected_max.map(|r| r.to_string()).unwrap_or(String::new()),
                    )
                    .as_bytes(),
                )
                .unwrap();
        }
    }
    #[test]
    fn playground() {
        let id = "11yv4j";
        // Given
        let context = before_each();
        let mut character = create_character();
        let fixture_file = "src/tests/common/fixtures/data/battle-all-skills-weapon-no-passives.json";
        let scenario = common::fixtures::battle_fixture::BattleFixture::load(fixture_file);

        // When
        for scenarii in scenario.iter() {
            if !scenarii.id().eq(id) {
                continue;
            }
            let mut character_status = Status::default();
            let job = JobName::from_string(scenarii.job().as_str());
            character_status.job = job.value() as u32;
            character_status.str = scenarii.base_str();
            character_status.agi = scenarii.base_agi();
            character_status.vit = scenarii.base_vit();
            character_status.dex = scenarii.base_dex();
            character_status.int = scenarii.base_int();
            character_status.luk = scenarii.base_luk();
            character_status.base_level = scenarii.base_level();
            character_status.job_level = scenarii.job_level();
            character_status.hp = scenarii.max_hp() as u32;
            character_status.sp = scenarii.max_sp() as u32;
            character.status = character_status;
            let item_id = scenarii.equipments().weapon().as_ref().unwrap().item_id();
            if item_id >= 0 {
                equip_item_from_id(&mut character, item_id as u32);
            } else {
                takeoff_weapon(&mut character);
            }
            if let Some(ammo) = scenarii.ammo() {
                equip_item_from_name(&mut character, ammo.as_str());
            }
            let target = create_mob(1, scenarii.target().to_uppercase().as_str());
            let skill = skills::skill_enums::to_object(
                SkillEnum::from_id(scenarii.skill_to_use().skid()),
                scenarii.skill_to_use().level(),
            )
            .unwrap();
            let skill_config = GlobalConfigService::instance().get_skill_config(skill.id()).clone();
            let offensive_skill = skill.as_offensive_skill().unwrap();

            let min = context
                .skill_min_service
                .calculate_damage(status_snapshot!(context, character), &target.status, offensive_skill);
            let max = context
                .skill_max_service
                .calculate_damage(status_snapshot!(context, character), &target.status, offensive_skill);

            let assert_min = scenarii.min_dmg().max(1) - 1 <= min && min <= scenarii.min_dmg() + 1;
            let assert_max = scenarii.max_dmg().max(1) - 1 <= max && max <= scenarii.max_dmg() + 1;
            println!(
                "Passed: {}, min: {}/{}, max: {}/{}",
                assert_min && assert_max,
                min,
                scenarii.min_dmg(),
                max,
                scenarii.max_dmg()
            );
        }
    }
}

#[cfg(test)]
#[cfg(not(feature = "integration_tests"))]
mod act_start_time_tests {
    use std::time::Duration;

    use models::enums::skill_enums::SkillEnum;
    use models::status::KnownSkill;
    use movement::position::Position;
    use packets::packets::PacketZcNotifySkill;

    use crate::server::model::map_item::{MapItemSnapshot, ToMapItem};
    use crate::status_snapshot;
    use crate::tests::common::character_helper::create_character;
    use crate::tests::common::mob_helper::create_mob;
    use crate::tests::skill_service_test::before_each;
    use crate::util::tick::get_tick_client;

    #[test]
    fn test_skill_damage_notify_should_carry_start_time() {
        // Given
        let context = before_each();
        let mut character = create_character();
        let mob_item_id = 82322;
        let mob = create_mob(mob_item_id, "PORING");
        let target = MapItemSnapshot {
            map_item: mob.to_map_item(),
            position: Position {
                x: character.x + 1,
                y: character.y + 1,
                dir: 0,
            },
        };
        let known_skill = KnownSkill {
            value: SkillEnum::SmBash,
            level: 10,
        };
        character.status.sp = 1000;
        character.set_skill_in_use(Some(mob_item_id), 0, known_skill.into());
        let source_status = status_snapshot!(context, character);
        let tick_before_call = get_tick_client();
        // When
        let used = context
            .skill_service
            .do_use_skill(&mut character, Some(target), source_status, Some(&mob.status), 1);
        // Then
        assert!(used.is_some());
        context
            .test_context
            .increment_latch()
            .wait_expected_count_with_timeout(1, Duration::from_millis(200));
        let packets = context.test_context.get_sent_packet(vec![PacketZcNotifySkill::PACKET_ID]);
        let packet = cast!(packets[0], PacketZcNotifySkill);
        assert!(
            packet.start_time >= tick_before_call,
            "start_time {} < {}",
            packet.start_time,
            tick_before_call
        );
    }

    #[test]
    fn arrow_shower_splash_radius_is_two() {
        let radius = |skill: SkillEnum, level: u8| {
            skills::skill_enums::to_object(skill, level)
                .unwrap()
                .as_offensive_skill()
                .and_then(|offensive| offensive.splash_radius())
        };

        assert_eq!(radius(SkillEnum::AcShower, 1), Some(2));
        assert_eq!(radius(SkillEnum::WzStormgust, 1), None);
        assert_eq!(radius(SkillEnum::BaFrostjoker, 1), None);
    }

    #[test]
    fn per_level_splash_radius_is_generated() {
        let radius = |level: u8| {
            skills::skill_enums::to_object(SkillEnum::SmMagnum, level)
                .unwrap()
                .as_offensive_skill()
                .and_then(|offensive| offensive.splash_radius())
        };

        assert_eq!(radius(1), Some(2));
        assert_eq!(radius(10), Some(2));
    }
}

#[cfg(test)]
mod heal_tests {
    use models::enums::skill::SkillType;
    use models::enums::skill_enums::SkillEnum;

    use crate::server::service::skill_service::{OffensiveRoute, SkillService};
    use crate::tests::skill_service_test::before_each;

    #[test]
    fn test_heal_amount_pre_re_formula() {
        let context = before_each();

        assert_eq!(context.skill_service.heal_amount(SkillEnum::AlHeal.id(), 10, 50, 30), 840);
        assert_eq!(context.skill_service.heal_amount(SkillEnum::AlHeal.id(), 1, 50, 30), 120);
    }

    #[test]
    fn test_heal_amount_low_stats_and_invalid_level() {
        let context = before_each();

        assert_eq!(context.skill_service.heal_amount(SkillEnum::AlHeal.id(), 5, 1, 1), 0);
        assert_eq!(context.skill_service.heal_amount(SkillEnum::AlHeal.id(), 11, 50, 30), 0);
        assert_eq!(context.skill_service.heal_amount(SkillEnum::AlHeal.id(), 0, 50, 30), 0);
    }

    #[test]
    fn test_first_aid_heal_amount_from_config() {
        let context = before_each();

        assert_eq!(context.skill_service.heal_amount(SkillEnum::NvFirstaid.id(), 1, 1, 1), 5);
        assert_eq!(context.skill_service.heal_amount(SkillEnum::NvFirstaid.id(), 1, 99, 99), 5);
    }

    #[test]
    fn test_heal_skills_have_server_effect() {
        let heal = skills::skill_enums::to_object(SkillEnum::AlHeal, 1).unwrap();
        let first_aid = skills::skill_enums::to_object(SkillEnum::NvFirstaid, 1).unwrap();

        assert_eq!(SkillService::offensive_route(heal.as_ref()), OffensiveRoute::Heal);
        assert!(SkillService::has_server_effect(heal.as_ref(), true));
        assert!(SkillService::has_server_effect(heal.as_ref(), false));
        assert_eq!(first_aid.skill_type(), SkillType::Support);
        assert!(SkillService::has_server_effect(first_aid.as_ref(), true));
    }
}
