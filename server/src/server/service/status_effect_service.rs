// Nothing inflicts a status effect yet, so only tests call these.
#![allow(dead_code)]

use configuration::configuration::StatusEffectJx1Config;
use models::enums::element::Element;
use models::enums::status::StatusEffect;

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

pub fn element_factor(_cfg: &StatusEffectJx1Config, _attack: Element, _target: Element) -> f32 {
    todo!("element_factor")
}

pub fn level_factor(_cfg: &StatusEffectJx1Config, _attacker_level: u32, _target_level: u32) -> f32 {
    todo!("level_factor")
}

pub fn inflict_chance(_cfg: &StatusEffectJx1Config, _input: &InflictChanceInput) -> f32 {
    todo!("inflict_chance")
}

pub fn roll_inflict(_chance: f32, _rng: &mut fastrand::Rng) -> bool {
    todo!("roll_inflict")
}

#[allow(clippy::too_many_arguments)]
pub fn effect_duration(
    _cfg: &StatusEffectJx1Config,
    _effect: StatusEffect,
    _source_duration: Option<u32>,
    _attacker_duration_bonus_percent: f32,
    _target_duration_reduction_percent: f32,
    _is_pvp: bool,
    _target_is_boss: bool,
) -> u32 {
    todo!("effect_duration")
}
