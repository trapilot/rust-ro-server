// Nothing inflicts a status effect yet, so only tests call these.
#![allow(dead_code)]

use configuration::configuration::{SkillStatusOnHit, StatusEffectJx1Config};
use models::enums::EnumWithStringValue;
use models::enums::bonus::BonusType;
use models::enums::element::Element;
use models::enums::status::StatusEffect;

use crate::server::model::status_effect::{ActiveStatusEffects, InflictSource, StatusEffectApplication, StatusInflictRequest};

#[derive(Debug, Clone, Copy)]
pub struct InflictChanceInput {
    pub effect: StatusEffect,
    pub source_rate: f32,
    pub attacker_rate_bonus_percent: f32,
    pub attacker_level: u32,
    pub target_level: u32,
    pub attack_element: Element,
    pub target_element: Element,
    pub element_resistance: f32,
    pub status_resistance: f32,
    pub resistance_reduction: f32,
    pub guaranteed: bool,
    pub target_is_boss: bool,
    pub target_is_immune: bool,
}

fn overcomes(element: Element) -> Option<Element> {
    match element {
        Element::Neutral => Some(Element::Wind),
        Element::Wind => Some(Element::Earth),
        Element::Earth => Some(Element::Water),
        Element::Water => Some(Element::Fire),
        Element::Fire => Some(Element::Neutral),
        _ => None,
    }
}

pub fn element_factor(cfg: &StatusEffectJx1Config, attack: Element, target: Element) -> f32 {
    if overcomes(attack) == Some(target) {
        cfg.element_counter_bonus
    } else if overcomes(target) == Some(attack) {
        cfg.element_countered_malus
    } else {
        1.0
    }
}

pub fn level_factor(cfg: &StatusEffectJx1Config, attacker_level: u32, target_level: u32) -> f32 {
    let level_gap = attacker_level as i64 - target_level as i64;
    // Not f32::clamp: it panics when the configured bounds are inverted.
    (1.0 + level_gap as f32 * cfg.level_factor_per_level)
        .max(cfg.level_factor_min)
        .min(cfg.level_factor_max)
}

/// In percent.
pub fn inflict_chance(cfg: &StatusEffectJx1Config, input: &InflictChanceInput) -> f32 {
    let Some(entry) = cfg.entry(input.effect.as_str()) else {
        return 0.0;
    };
    if input.target_is_immune || (input.target_is_boss && entry.boss_immune) {
        return 0.0;
    }
    let resistance = (input.element_resistance + input.status_resistance - input.resistance_reduction).max(0.0);
    let chance = input.source_rate
        * (1.0 + input.attacker_rate_bonus_percent / 100.0)
        * level_factor(cfg, input.attacker_level, input.target_level)
        * element_factor(cfg, input.attack_element, input.target_element)
        * 100.0
        / (100.0 + resistance);
    let cap = if input.guaranteed { cfg.p_guaranteed } else { cfg.p_max };
    chance.max(0.0).min(cap)
}

pub fn roll_inflict(chance: f32, rng: &mut fastrand::Rng) -> bool {
    rng.f32() * 100.0 < chance
}

/// In milliseconds.
#[allow(clippy::too_many_arguments)]
pub fn effect_duration(
    cfg: &StatusEffectJx1Config,
    effect: StatusEffect,
    source_duration: Option<u32>,
    attacker_duration_bonus_percent: f32,
    target_duration_reduction_percent: f32,
    is_pvp: bool,
    target_is_boss: bool,
) -> u32 {
    let Some(entry) = cfg.entry(effect.as_str()) else {
        return 0;
    };
    let mut duration = source_duration.unwrap_or(entry.duration) as f32 * (1.0 + attacker_duration_bonus_percent / 100.0) * 100.0
        / (100.0 + target_duration_reduction_percent.max(0.0));
    if is_pvp {
        duration *= cfg.pvp_duration_factor;
    }
    if target_is_boss && !entry.boss_immune {
        duration *= cfg.boss_duration_factor;
    }
    (duration.round() as u32).max(entry.min).min(entry.max)
}

pub struct InflictTarget<'a> {
    pub level: u32,
    pub element: Element,
    pub is_boss: bool,
    pub bonuses: &'a [BonusType],
}

pub fn basic_attack_sources(
    _cfg: &StatusEffectJx1Config,
    _attack_element: Element,
    _attacker_bonuses: &[BonusType],
    _hit_damage: u32,
) -> Vec<InflictSource> {
    vec![]
}

pub fn skill_sources(_cfg: &StatusEffectJx1Config, _entries: &[&SkillStatusOnHit], _attacker_bonuses: &[BonusType]) -> Vec<InflictSource> {
    vec![]
}

pub fn request_chance(
    _cfg: &StatusEffectJx1Config,
    _request: &StatusInflictRequest,
    _source: &InflictSource,
    _target: &InflictTarget,
) -> f32 {
    0.0
}

pub fn resolve_inflict(
    _cfg: &StatusEffectJx1Config,
    _request: &StatusInflictRequest,
    _target: &InflictTarget,
    _rng: &mut fastrand::Rng,
) -> Vec<StatusEffectApplication> {
    vec![]
}

pub fn slowed_walk_delay(speed: u16, _effects: &ActiveStatusEffects) -> u16 {
    speed
}

pub fn slowed_aspd(aspd: f32, _effects: &ActiveStatusEffects) -> f32 {
    aspd
}

pub fn slowed_delay_ms(ms: u32, _effects: &ActiveStatusEffects) -> u32 {
    ms
}

pub fn weakened_damage(damage: u32, _effects: &ActiveStatusEffects) -> u32 {
    damage
}

pub fn dot_damage_dealt(_cfg: &StatusEffectJx1Config, _effect: StatusEffect, _hp: u32, _damage: u32) -> u32 {
    0
}
