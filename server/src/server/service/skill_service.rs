use std::mem;
use std::sync::mpsc::SyncSender;

use models::enums::EnumWithNumberValue;
use models::enums::action::ActionType;
use models::enums::client_effect_icon::ClientEffectIcon;
use models::enums::element::Element;
use models::enums::skill::{SkillTargetType, SkillType, UseSkillFailure, UseSkillFailureClientSideType};
use models::enums::skill_enums::SkillEnum;
use models::item::NormalInventoryItem;
use models::status::StatusSnapshot;
use models::status_bonus::TemporaryStatusBonuses;
use packets::packets::{
    PacketZcAckToUseSkill, PacketZcActionFailure, PacketZcMsgStateChange2, PacketZcNotifyGroundSkill, PacketZcNotifySkill,
    PacketZcUseSkill, PacketZcUseSkillAck,
};
use skills::{OffensiveSkill, Skill};

use crate::packets::packets::Packet;
use crate::server::model::action::{Damage, GroundSkillTarget, GroundSkillUsed, SkillCasted, SkillCost, SkillUsed};
use crate::server::model::events::client_notification::{AreaNotification, AreaNotificationRangeType, CharNotification, Notification};
use crate::server::model::events::persistence_event::PersistenceEvent;
use crate::server::model::map_item::{MapItemSnapshot, MapItemType};
use crate::server::service::battle_service::BattleService;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::status_service::StatusService;
use crate::server::state::character::Character;
use crate::util::tick::get_tick_client;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OffensiveRoute {
    SelfBuff,
    SingleTarget,
    SelfArea { radius: u8, skip_center: bool },
    Heal,
    Unsupported,
}

const MAX_BASE_SKILL_RANGE: i32 = 14;

const SELF_AREA_SKILLS: [SkillEnum; 3] = [SkillEnum::SmMagnum, SkillEnum::WzFrostnova, SkillEnum::AscMeteorassault];

pub(crate) const HEAL_SKILLS: [SkillEnum; 2] = [SkillEnum::AlHeal, SkillEnum::NvFirstaid];

struct HealEffect {
    packets: Vec<u8>,
    target_id: u32,
    damage: i32,
    heal: u32,
    attack_motion: i32,
    damage_motion: u32,
}

pub enum AreaHeader {
    Ground { x: u16, y: u16 },
    SelfCast,
}

pub struct AreaCast {
    pub center: (u16, u16),
    pub radius: u8,
    pub skip_center: bool,
    pub header: AreaHeader,
}

pub fn area_hit_action(hit_count: i8) -> ActionType {
    if hit_count.abs() < 2 {
        ActionType::Splash
    } else {
        ActionType::Skill
    }
}

#[allow(dead_code)]
pub struct SkillService {
    client_notification_sender: SyncSender<Notification>,
    persistence_event_sender: SyncSender<PersistenceEvent>,
    configuration_service: &'static GlobalConfigService,
    battle_service: BattleService,
    status_service: &'static StatusService,
    force_no_delay: bool,
}

impl SkillService {
    pub fn new(
        client_notification_sender: SyncSender<Notification>,
        persistence_event_sender: SyncSender<PersistenceEvent>,
        battle_service: BattleService,
        status_service: &'static StatusService,
        configuration_service: &'static GlobalConfigService,
    ) -> SkillService {
        SkillService {
            client_notification_sender,
            persistence_event_sender,
            configuration_service,
            battle_service,
            status_service,
            force_no_delay: false,
        }
    }

    pub fn effective_skill_range(character: &Character, skill: &dyn Skill) -> i32 {
        if matches!(skill.target_type(), SkillTargetType::MySelf | SkillTargetType::Party) {
            return 0;
        }
        let base = (skill.range() as i32).abs().min(MAX_BASE_SKILL_RANGE);
        let bonus = skill.range_bonus_skill().map_or(0, |bonus_skill| {
            character
                .status
                .known_skills
                .iter()
                .find(|known| known.value == bonus_skill)
                .map_or(0, |known| known.level as i32)
        });
        base + bonus
    }

    pub fn heal_amount(&self, skill_id: u32, level: u8, base_level: u32, int: u16) -> u32 {
        let Some(config) = self.configuration_service.find_skill_config(skill_id) else {
            return 0;
        };
        if level == 0 {
            return 0;
        }
        if let Some(healbase_per_level) = config.healbase_per_level() {
            return match healbase_per_level.get(level as usize) {
                Some(&healbase) if healbase != f32::MAX => ((base_level + int as u32) / 8) * healbase as u32,
                _ => 0,
            };
        }
        (*config.healhp()).unwrap_or(0).max(0) as u32
    }

    fn is_heal_skill(skill: &dyn Skill) -> bool {
        SkillEnum::try_from_value(skill.id()).is_ok_and(|skill_enum| HEAL_SKILLS.contains(&skill_enum))
    }

    pub fn heal_target_accepted(skill: &dyn Skill, target_is_character: bool, target_status: &StatusSnapshot) -> bool {
        !Self::is_heal_skill(skill) || target_is_character || matches!(target_status.element(), Element::Undead)
    }

    pub fn offensive_route(skill: &dyn Skill) -> OffensiveRoute {
        let target_type = skill.target_type();
        if Self::is_heal_skill(skill) {
            return OffensiveRoute::Heal;
        }
        if skill.is_no_damage() {
            return if target_type == SkillTargetType::MySelf && !skill.bonuses_to_self(0).is_empty() {
                OffensiveRoute::SelfBuff
            } else {
                OffensiveRoute::Unsupported
            };
        }
        match target_type {
            SkillTargetType::Target => match skill.as_offensive_skill() {
                Some(offensive) if offensive.dmg_atk().is_some() || offensive.dmg_matk().is_some() => OffensiveRoute::SingleTarget,
                _ => OffensiveRoute::Unsupported,
            },
            SkillTargetType::MySelf => {
                let skill_enum = SkillEnum::try_from_value(skill.id()).ok();
                let radius = skill.as_offensive_skill().and_then(|offensive| offensive.splash_radius());
                match (skill_enum, radius) {
                    (Some(skill_enum), Some(radius)) if SELF_AREA_SKILLS.contains(&skill_enum) => OffensiveRoute::SelfArea {
                        radius,
                        skip_center: skill_enum == SkillEnum::WzFrostnova,
                    },
                    _ => OffensiveRoute::Unsupported,
                }
            }
            _ => OffensiveRoute::Unsupported,
        }
    }

    pub fn has_server_effect(skill: &dyn Skill, target_is_character: bool) -> bool {
        match skill.skill_type() {
            SkillType::Offensive => Self::offensive_route(skill) != OffensiveRoute::Unsupported,
            SkillType::Support => match skill.target_type() {
                SkillTargetType::MySelf => !skill.bonuses_to_self(0).is_empty() || Self::is_heal_skill(skill),
                SkillTargetType::Party => !skill.bonuses_to_self(0).is_empty() || !skill.bonuses_to_party(0).is_empty(),
                _ => target_is_character && !skill.bonuses_to_target(0).is_empty(),
            },
            SkillType::Interactive | SkillType::Performance | SkillType::Passive => false,
        }
    }

    fn use_skill_packet(source_id: u32, target_id: u32, skill: &dyn Skill) -> Vec<u8> {
        Self::use_skill_packet_with_level(source_id, target_id, skill, skill.level() as i16)
    }

    fn use_skill_packet_with_level(source_id: u32, target_id: u32, skill: &dyn Skill, level: i16) -> Vec<u8> {
        let mut packet = PacketZcUseSkill::new();
        packet.set_src_aid(source_id);
        packet.set_target_aid(target_id);
        packet.set_skid(skill.id() as u16);
        packet.set_level(level);
        packet.set_result(true);
        packet.fill_raw();
        mem::take(packet.raw_mut())
    }

    pub fn force_no_delay(mut self) -> Self {
        self.force_no_delay = true;
        self
    }

    pub fn start_use_skill(
        &self,
        character: &mut Character,
        target: Option<MapItemSnapshot>,
        source_status: &StatusSnapshot,
        target_status: Option<&StatusSnapshot>,
        skill_id: u32,
        skill_level: u8,
        tick: u128,
    ) -> SkillCasted {
        if target.is_none() || target_status.is_none() {
            return SkillCasted::invalid();
        }
        let target_snapshot = target.unwrap();
        let Ok(skill) = SkillEnum::try_from_value(skill_id) else {
            return SkillCasted::invalid();
        };
        let Some(mut skill) = skills::skill_enums::to_object(skill, skill_level) else {
            return SkillCasted::invalid();
        };

        if !self.validate_cast_requirements(character, skill.as_ref(), source_status) {
            return SkillCasted::invalid();
        }

        if !character.is_idle() {
            return SkillCasted::invalid();
        }

        // TODO use char stats
        skill.update_cast_time((skill.base_cast_time() as f32 * self.status_service.cast_time_reduction(source_status)).ceil() as u32);
        skill.update_after_cast_act_delay(skill.base_after_cast_act_delay());
        skill.update_after_cast_walk_delay(skill.base_after_cast_walk_delay());
        self.send_cast_ack(character, target_snapshot.map_item().id(), 0, 0, skill.as_ref());
        let no_delay = self.force_no_delay || skill.cast_time() == 0;
        character.set_skill_in_use(target.map(|target| target.map_item().id()), tick, skill);
        let mut skill_usage_response = SkillCasted::valid();
        if no_delay {
            skill_usage_response = SkillCasted::no_delay();
        }

        skill_usage_response
    }

    fn validate_cast_requirements(&self, character: &mut Character, skill: &dyn Skill, source_status: &StatusSnapshot) -> bool {
        let validate_sp = skill.validate_sp(source_status);
        if validate_sp.is_err() {
            self.send_skill_fail_packet(character, UseSkillFailure::SpInsufficient);
            return false;
        }
        let validate_hp = skill.validate_hp(source_status);
        if validate_hp.is_err() {
            self.send_skill_fail_packet(character, UseSkillFailure::HpInsufficient);
            return false;
        }
        let maybe_ammo = character.status.ammo.map(|ammo| {
            (
                ammo.ammo_type,
                character
                    .get_item_from_inventory(ammo.inventory_index)
                    .map(|ammo_in_inventory| ammo_in_inventory.amount as u32)
                    .unwrap_or(0),
            )
        });
        let validate_ammo = skill.validate_ammo(maybe_ammo);
        if validate_ammo.is_err() {
            let mut packet_zc_action_failure = PacketZcActionFailure::new();
            packet_zc_action_failure.fill_raw();
            self.client_notification_sender
                .send(Notification::Char(CharNotification::new(
                    character.char_id,
                    mem::take(packet_zc_action_failure.raw_mut()),
                )))
                .unwrap_or_else(|_| error!("Failed to send notification packet_zc_action_failure to client"));
            return false;
        }

        let validate_weapon = skill.validate_weapon(source_status);
        if validate_weapon.is_err() {
            self.send_skill_fail_packet(character, UseSkillFailure::ThisWeapon);
            return false;
        }

        if skill.validate_spirit_sphere(source_status).is_err() {
            self.send_skill_fail_packet(character, UseSkillFailure::Level);
            return false;
        }

        if let Err(cause) = Self::consumable_cost(character, skill, source_status) {
            self.send_skill_fail_packet(character, cause);
            return false;
        }
        true
    }

    pub(crate) fn consumable_cost(
        character: &Character,
        skill: &dyn Skill,
        source_status: &StatusSnapshot,
    ) -> Result<SkillCost, UseSkillFailure> {
        let zeny = skill.validate_zeny(source_status).map_err(|_| UseSkillFailure::Money)?;
        let inventory = character.inventory_normal();
        let normal_items: Vec<NormalInventoryItem> = inventory.iter().map(|(_, item)| item.to_normal_item()).collect();
        let Some(required) = skill.validate_item(&normal_items)? else {
            return Ok(SkillCost { items: vec![], zeny });
        };
        let totals = Self::aggregate_required(&required).ok_or(UseSkillFailure::NeedItem)?;
        let mut items = Vec::with_capacity(totals.len());
        for (item_id, total) in totals {
            let (index, _) = inventory
                .iter()
                .find(|(_, item)| item.item_id == item_id && item.equip == 0 && item.amount >= total)
                .ok_or(UseSkillFailure::NeedItem)?;
            items.push((*index, total));
        }
        Ok(SkillCost { items, zeny })
    }

    pub(crate) fn has_consumable_cost(skill: &dyn Skill, source_status: &StatusSnapshot) -> bool {
        !matches!(skill.validate_zeny(source_status), Ok(0)) || !matches!(skill.validate_item(&Vec::new()), Ok(None))
    }

    pub(crate) fn aggregate_required(required: &[NormalInventoryItem]) -> Option<Vec<(i32, i16)>> {
        let mut totals: Vec<(i32, i16)> = Vec::with_capacity(required.len());
        for item in required {
            match totals.iter_mut().find(|(item_id, _)| *item_id == item.item_id) {
                Some(total) => total.1 = total.1.checked_add(item.amount)?,
                None => totals.push((item.item_id, item.amount)),
            }
        }
        Some(totals)
    }

    fn send_cast_ack(&self, character: &Character, target_id: u32, x: i16, y: i16, skill: &dyn Skill) {
        let mut packet_zc_useskill_ack2 = PacketZcUseSkillAck::new();
        packet_zc_useskill_ack2.set_target_id(target_id);
        packet_zc_useskill_ack2.set_x_pos(x);
        packet_zc_useskill_ack2.set_y_pos(y);
        packet_zc_useskill_ack2.set_skid(skill.id() as u16);
        packet_zc_useskill_ack2.set_property(12); // element
        packet_zc_useskill_ack2.set_delay_time(skill.cast_time()); // cast time
        packet_zc_useskill_ack2.set_aid(character.char_id);
        packet_zc_useskill_ack2.fill_raw();
        self.client_notification_sender
            .send(Notification::Area(AreaNotification::new(
                character.current_map_name().clone(),
                character.current_map_instance(),
                AreaNotificationRangeType::Fov {
                    x: character.x,
                    y: character.y,
                    exclude_id: None,
                },
                mem::take(packet_zc_useskill_ack2.raw_mut()),
            )))
            .unwrap_or_else(|_| error!("Failed to send notification packet_zc_useskill_ack2 to client"));
    }

    fn notify_skill_packet(
        &self,
        source_id: u32,
        source_status: &StatusSnapshot,
        skill: &dyn OffensiveSkill,
        damage: i32,
        target: &MapItemSnapshot,
    ) -> (Vec<u8>, i32, u32) {
        let mut packet_zc_notify_skill2 = PacketZcNotifySkill::new();
        packet_zc_notify_skill2.set_skid(skill.id() as u16);
        packet_zc_notify_skill2.set_target_id(target.map_item().id());
        packet_zc_notify_skill2.set_damage(damage);
        packet_zc_notify_skill2.set_start_time(get_tick_client());

        let attack_motion = self.status_service.attack_motion(source_status) as i32;
        packet_zc_notify_skill2.set_attack_mt(attack_motion);
        let target_damage_motion;
        if matches!(target.map_item.object_type(), MapItemType::Mob) {
            let mob = self.configuration_service.get_mob(target.map_item.client_item_class() as i32);
            target_damage_motion = mob.damage_motion as u32;
            packet_zc_notify_skill2.set_attacked_mt(mob.damage_motion);
        } else {
            const PLAYER_DAMAGE_MOTION: u32 = 480;
            target_damage_motion = PLAYER_DAMAGE_MOTION;
            packet_zc_notify_skill2.set_attacked_mt(PLAYER_DAMAGE_MOTION as i32);
        }
        packet_zc_notify_skill2.set_level(skill.level() as i16);

        packet_zc_notify_skill2.set_count(skill.hit_count().abs() as i16);
        packet_zc_notify_skill2.set_aid(source_id);
        packet_zc_notify_skill2.set_action(6); // TODO
        packet_zc_notify_skill2.fill_raw();
        (
            mem::take(packet_zc_notify_skill2.raw_mut()),
            attack_motion,
            target_damage_motion,
        )
    }

    fn heal_or_holy(
        &self,
        character: &Character,
        skill: &dyn Skill,
        source_status: &StatusSnapshot,
        target_status: &StatusSnapshot,
        target: &MapItemSnapshot,
    ) -> Option<HealEffect> {
        let heal = self.heal_amount(skill.id(), skill.level(), character.status.base_level, source_status.int());
        if heal == 0 {
            return None;
        }
        let target_id = target.map_item().id();
        match target.map_item().object_type() {
            MapItemType::Character => Some(HealEffect {
                packets: Self::use_skill_packet_with_level(character.char_id, target_id, skill, heal.min(i16::MAX as u32) as i16),
                target_id,
                damage: 0,
                heal,
                attack_motion: 0,
                damage_motion: 0,
            }),
            MapItemType::Mob if matches!(target_status.element(), Element::Undead) => {
                let offensive = skill.as_offensive_skill()?;
                let damage = (heal as f32 / 2.0 * BattleService::element_modifier(&offensive.element(), target_status)).floor() as i32;
                let (packets, attack_motion, damage_motion) =
                    self.notify_skill_packet(character.char_id, source_status, offensive, damage, target);
                Some(HealEffect {
                    packets,
                    target_id,
                    damage,
                    heal: 0,
                    attack_motion,
                    damage_motion,
                })
            }
            _ => None,
        }
    }

    pub fn do_use_skill(
        &self,
        character: &mut Character,
        target: Option<MapItemSnapshot>,
        source_status: &StatusSnapshot,
        target_status: Option<&StatusSnapshot>,
        tick: u128,
    ) -> Option<SkillUsed> {
        if target.is_none() || target_status.is_none() {
            character.clear_skill_in_use();
            return None;
        }

        if !self.is_cast_finished(character, tick) {
            return None;
        }
        let skill = &character.skill_in_use().skill;
        let (sp_requirement, hp_requirement) = (skill.validate_sp(source_status), skill.validate_hp(source_status));
        let (Ok(sp_cost), Ok(hp_cost)) = (sp_requirement.as_ref(), hp_requirement.as_ref()) else {
            let cause = if sp_requirement.is_err() {
                UseSkillFailure::SpInsufficient
            } else {
                UseSkillFailure::HpInsufficient
            };
            character.clear_skill_in_use();
            self.send_skill_fail_packet(character, cause);
            return None;
        };
        let (sp_cost, hp_cost) = (*sp_cost, *hp_cost);
        let cost = match Self::consumable_cost(character, skill.as_ref(), source_status) {
            Ok(cost) => cost,
            Err(cause) => {
                character.clear_skill_in_use();
                self.send_skill_fail_packet(character, cause);
                return None;
            }
        };
        let skill = &character.skill_in_use().skill;
        let mut skill_type = skill.skill_type();
        let mut heal_to_target: u32 = 0;
        let mut damage: i32 = 0;
        let mut packets: Vec<u8> = vec![];
        let mut attack_motion: i32 = 0;
        let mut target_id = character.char_id;
        let mut target_damage_motion: u32 = 0;
        let mut bonuses_to_target = TemporaryStatusBonuses::empty();
        let mut bonuses_to_self = TemporaryStatusBonuses::empty();
        match skill.skill_type() {
            SkillType::Offensive => match Self::offensive_route(skill.as_ref()) {
                OffensiveRoute::SelfBuff => {
                    bonuses_to_self = skill.bonuses_to_self(tick);
                    packets = Self::use_skill_packet(character.char_id, character.char_id, skill.as_ref());
                }
                OffensiveRoute::SingleTarget => {
                    let skill = skill.as_offensive_skill().unwrap();
                    damage = self.calculate_damage(source_status, target_status.as_ref().unwrap(), skill);
                    let target = target.as_ref().unwrap();
                    target_id = target.map_item().id();
                    (packets, attack_motion, target_damage_motion) =
                        self.notify_skill_packet(character.char_id, source_status, skill, damage, target);
                }
                OffensiveRoute::Heal => {
                    let Some(effect) = self.heal_or_holy(
                        character,
                        skill.as_ref(),
                        source_status,
                        target_status.as_ref().unwrap(),
                        target.as_ref().unwrap(),
                    ) else {
                        character.clear_skill_in_use();
                        self.send_skill_fail_packet(character, UseSkillFailure::Level);
                        return None;
                    };
                    if effect.heal > 0 {
                        skill_type = SkillType::Support;
                    }
                    (packets, target_id, damage, heal_to_target) = (effect.packets, effect.target_id, effect.damage, effect.heal);
                    (attack_motion, target_damage_motion) = (effect.attack_motion, effect.damage_motion);
                }
                OffensiveRoute::SelfArea { .. } | OffensiveRoute::Unsupported => {
                    character.clear_skill_in_use();
                    return None;
                }
            },
            SkillType::Interactive | SkillType::Performance | SkillType::Passive => {
                character.clear_skill_in_use();
                return None;
            }
            SkillType::Support => {
                let target_is_character = matches!(target.as_ref().unwrap().map_item().object_type(), MapItemType::Character);
                if !Self::has_server_effect(skill.as_ref(), target_is_character) {
                    character.clear_skill_in_use();
                    return None;
                }
                if Self::is_heal_skill(skill.as_ref()) {
                    let Some(effect) = self.heal_or_holy(
                        character,
                        skill.as_ref(),
                        source_status,
                        target_status.as_ref().unwrap(),
                        target.as_ref().unwrap(),
                    ) else {
                        character.clear_skill_in_use();
                        self.send_skill_fail_packet(character, UseSkillFailure::Level);
                        return None;
                    };
                    (packets, target_id, heal_to_target) = (effect.packets, effect.target_id, effect.heal);
                } else {
                    let skill = skill.as_supportive_skill().unwrap();
                    if skill.target_type() == SkillTargetType::MySelf {
                        bonuses_to_self = skill.bonuses_to_self(tick);
                    } else if skill.target_type() == SkillTargetType::Party {
                        bonuses_to_self = skill.bonuses_to_self(tick);
                        if bonuses_to_self.is_empty() {
                            bonuses_to_self = skill.bonuses_to_party(tick);
                        }
                    } else {
                        bonuses_to_target = skill.bonuses_to_target(tick);
                        target_id = target.as_ref().unwrap().map_item().id();
                    }
                    packets = Self::use_skill_packet(character.char_id, target_id, skill);
                }
            }
        }
        character.update_skill_used_at_tick(tick);
        if !packets.is_empty() {
            self.client_notification_sender
                .send(Notification::Area(AreaNotification::new(
                    character.current_map_name().clone(),
                    character.current_map_instance(),
                    AreaNotificationRangeType::Fov {
                        x: character.x,
                        y: character.y,
                        exclude_id: None,
                    },
                    packets,
                )))
                .unwrap_or_else(|_| error!("Failed to send notification packet_zc_use_skill to client"));
        }

        self.send_post_delay(character);

        Some(SkillUsed {
            skill_type,
            source_id: character.char_id,
            target_id,
            damage_to_target: damage,
            damage_to_self: 0,
            effects: vec![],
            bonuses_to_target,
            bonuses_to_self,
            attacked_at: tick + attack_motion as u128,
            damage_motion: target_damage_motion,
            sp_cost,
            hp_cost,
            cost,
            heal_to_target,
        })
    }

    pub fn is_cast_finished(&self, character: &Character, tick: u128) -> bool {
        self.force_no_delay || tick >= character.skill_in_use().start_skill_tick + character.skill_in_use().skill.cast_time() as u128
    }

    fn send_post_delay(&self, character: &Character) {
        let after_cast_delay = character.skill_in_use().skill.after_cast_act_delay();
        if after_cast_delay > 0 {
            let mut packet_zc_msg_state_change = PacketZcMsgStateChange2::new();
            packet_zc_msg_state_change.set_aid(character.char_id);
            packet_zc_msg_state_change.set_index(ClientEffectIcon::PostDelay as i16);
            packet_zc_msg_state_change.set_remain_ms(after_cast_delay);
            packet_zc_msg_state_change.set_state(true);
            packet_zc_msg_state_change.fill_raw();
            self.client_notification_sender
                .send(Notification::Char(CharNotification::new(
                    character.char_id,
                    mem::take(packet_zc_msg_state_change.raw_mut()),
                )))
                .unwrap_or_else(|_| error!("Failed to send EFST_POSTDELAY to client"));
        }
    }

    pub fn start_use_ground_skill(
        &self,
        character: &mut Character,
        source_status: &StatusSnapshot,
        skill_id: u32,
        skill_level: u8,
        x: u16,
        y: u16,
        tick: u128,
    ) -> SkillCasted {
        let Ok(skill) = SkillEnum::try_from_value(skill_id) else {
            return SkillCasted::invalid();
        };
        let Some(mut skill) = skills::skill_enums::to_object(skill, skill_level) else {
            return SkillCasted::invalid();
        };
        if !self.validate_cast_requirements(character, skill.as_ref(), source_status) {
            return SkillCasted::invalid();
        }
        if !character.is_idle() {
            return SkillCasted::invalid();
        }

        skill.update_cast_time((skill.base_cast_time() as f32 * self.status_service.cast_time_reduction(source_status)).ceil() as u32);
        skill.update_after_cast_act_delay(skill.base_after_cast_act_delay());
        skill.update_after_cast_walk_delay(skill.base_after_cast_walk_delay());
        self.send_cast_ack(character, 0, x as i16, y as i16, skill.as_ref());

        let no_delay = self.force_no_delay || skill.cast_time() == 0;
        character.set_ground_skill_in_use(x, y, tick, skill);
        if no_delay { SkillCasted::no_delay() } else { SkillCasted::valid() }
    }

    pub fn do_use_area_skill(
        &self,
        character: &mut Character,
        source_status: &StatusSnapshot,
        area: &AreaCast,
        targets: &[GroundSkillTarget],
        tick: u128,
    ) -> Option<GroundSkillUsed> {
        let skill = &character.skill_in_use().skill;
        let (sp_requirement, hp_requirement) = (skill.validate_sp(source_status), skill.validate_hp(source_status));
        let (Ok(sp_cost), Ok(hp_cost)) = (sp_requirement.as_ref(), hp_requirement.as_ref()) else {
            let cause = if sp_requirement.is_err() {
                UseSkillFailure::SpInsufficient
            } else {
                UseSkillFailure::HpInsufficient
            };
            character.clear_skill_in_use();
            self.send_skill_fail_packet(character, cause);
            return None;
        };
        let (sp_cost, hp_cost) = (*sp_cost, *hp_cost);
        let cost = match Self::consumable_cost(character, skill.as_ref(), source_status) {
            Ok(cost) => cost,
            Err(cause) => {
                character.clear_skill_in_use();
                self.send_skill_fail_packet(character, cause);
                return None;
            }
        };
        let skill = &character.skill_in_use().skill;
        let Some(offensive) = skill.as_offensive_skill() else {
            character.clear_skill_in_use();
            return None;
        };

        let start_time = get_tick_client();
        let attack_motion = self.status_service.attack_motion(source_status) as i32;
        let mut packets = match area.header {
            AreaHeader::Ground { x, y } => {
                let mut ground_packet = PacketZcNotifyGroundSkill::new();
                ground_packet.set_skid(offensive.id() as u16);
                ground_packet.set_aid(character.char_id);
                ground_packet.set_level(offensive.level() as i16);
                ground_packet.set_x_pos(x as i16);
                ground_packet.set_y_pos(y as i16);
                ground_packet.set_start_time(start_time);
                ground_packet.fill_raw();
                mem::take(ground_packet.raw_mut())
            }
            AreaHeader::SelfCast => Self::use_skill_packet(character.char_id, character.char_id, skill.as_ref()),
        };

        let mut damages = Vec::with_capacity(targets.len());
        for target in targets {
            let damage = self.calculate_damage(source_status, &target.status, offensive);
            let damage_motion = self.configuration_service.get_mob(target.mob_class).damage_motion;
            let mut hit_packet = PacketZcNotifySkill::new();
            hit_packet.set_skid(offensive.id() as u16);
            hit_packet.set_aid(character.char_id);
            hit_packet.set_target_id(target.mob_id);
            hit_packet.set_start_time(start_time);
            hit_packet.set_attack_mt(attack_motion);
            hit_packet.set_attacked_mt(damage_motion);
            hit_packet.set_damage(damage);
            hit_packet.set_level(offensive.level() as i16);
            hit_packet.set_count(offensive.hit_count().abs() as i16);
            hit_packet.set_action(area_hit_action(offensive.hit_count()).value() as u8);
            hit_packet.fill_raw();
            packets.extend(hit_packet.raw_mut().iter());
            damages.push(Damage {
                target_id: target.mob_id,
                attacker_id: character.char_id,
                damage: u32::try_from(damage).unwrap_or(0),
                attacked_at: tick + attack_motion as u128,
                damage_motion: damage_motion as u32,
            });
        }
        self.client_notification_sender
            .send(Notification::Area(AreaNotification::new(
                character.current_map_name().clone(),
                character.current_map_instance(),
                AreaNotificationRangeType::Fov {
                    x: character.x,
                    y: character.y,
                    exclude_id: None,
                },
                packets,
            )))
            .unwrap_or_else(|_| error!("Failed to send ground skill notification to client"));

        character.update_skill_used_at_tick(tick);
        self.send_post_delay(character);

        Some(GroundSkillUsed {
            sp_cost,
            hp_cost,
            cost,
            damages,
        })
    }

    pub fn after_skill_used(&self, character: &mut Character, tick: u128) {
        let used_at = character.skill_in_use().used_at_tick.unwrap();
        if tick < used_at + character.skill_in_use().skill.after_cast_act_delay() as u128 {
            return;
        }
        character.clear_skill_in_use();
    }

    pub(crate) fn send_skill_fail_packet(&self, character: &mut Character, cause: UseSkillFailure) {
        let mut packet_zc_ack_touseskill = PacketZcAckToUseSkill::new();
        packet_zc_ack_touseskill.set_cause(cause.value() as u8);
        packet_zc_ack_touseskill.set_num(UseSkillFailureClientSideType::SkillFailed.value() as u32);
        packet_zc_ack_touseskill.set_result(false);
        packet_zc_ack_touseskill.fill_raw();
        self.client_notification_sender
            .send(Notification::Char(CharNotification::new(
                character.char_id,
                mem::take(packet_zc_ack_touseskill.raw_mut()),
            )))
            .unwrap_or_else(|_| error!("Failed to send notification packet_zc_ack_touseskill to client"));
    }

    pub fn calculate_damage(&self, source_status: &StatusSnapshot, target_status: &StatusSnapshot, skill: &dyn OffensiveSkill) -> i32 {
        self.battle_service.calculate_damage(source_status, target_status, Some(skill))
    }
}
