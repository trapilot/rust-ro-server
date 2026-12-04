use configuration::configuration::{SkillStatusOnHit, StatusEffectWuxiaConfig, StatusEffectWuxiaEntry};
use models::enums::bonus::BonusType;
use models::enums::element::Element;
use models::enums::status::StatusEffect;
use models::enums::{EnumWithNumberValue, EnumWithStringValue};
use models::status::StatusSnapshot;

use crate::server::model::status_effect::{
    ActiveStatusEffects, DebuffStat, DebuffTarget, InflictSource, StatusEffectApplication, StatusInflictRequest, is_debuff,
};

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

pub fn element_factor(cfg: &StatusEffectWuxiaConfig, attack: Element, target: Element) -> f32 {
    if overcomes(attack) == Some(target) {
        cfg.element_counter_bonus
    } else if overcomes(target) == Some(attack) {
        cfg.element_countered_malus
    } else {
        1.0
    }
}

pub fn level_factor(cfg: &StatusEffectWuxiaConfig, attacker_level: u32, target_level: u32) -> f32 {
    let level_gap = attacker_level as i64 - target_level as i64;
    // Not f32::clamp: it panics when the configured bounds are inverted.
    (1.0 + level_gap as f32 * cfg.level_factor_per_level)
        .max(cfg.level_factor_min)
        .min(cfg.level_factor_max)
}

/// In percent.
pub fn inflict_chance(cfg: &StatusEffectWuxiaConfig, input: &InflictChanceInput) -> f32 {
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
    cfg: &StatusEffectWuxiaConfig,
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

/// The target's ResistDown totals, copied out so the roll does not borrow it.
#[derive(Debug, Clone, Default)]
pub struct ResistanceReduction {
    status: f32,
    elements: Vec<(Element, f32)>,
}

impl ResistanceReduction {
    pub fn of(cfg: &StatusEffectWuxiaConfig, effects: &ActiveStatusEffects) -> Self {
        let elements = effects
            .debuffs()
            .iter()
            .filter_map(|debuff| match debuff.target {
                DebuffTarget::Element(element) => Some((element, effects.resist_down_element(cfg, element))),
                DebuffTarget::Stat(_) => None,
            })
            .collect();
        Self {
            status: effects.resist_down_status(cfg),
            elements,
        }
    }

    fn against(&self, element: Option<Element>) -> f32 {
        let reduced = self.elements.iter().find(|(reduced, _)| Some(*reduced) == element);
        self.status + reduced.map_or(0.0, |(_, percent)| *percent)
    }
}

pub struct InflictTarget<'a> {
    pub level: u32,
    pub element: Element,
    pub is_boss: bool,
    pub bonuses: &'a [BonusType],
    pub resistance_reduction: ResistanceReduction,
}

type EffectBonus = fn(&BonusType) -> Option<(StatusEffect, f32)>;

fn status_resistance(bonus: &BonusType) -> Option<(StatusEffect, f32)> {
    match bonus {
        BonusType::ResistanceToStatusPercentage(effect, value) => Some((*effect, *value)),
        _ => None,
    }
}

fn status_rate_bonus(bonus: &BonusType) -> Option<(StatusEffect, f32)> {
    match bonus {
        BonusType::StatusRateBonusPercentage(effect, value) => Some((*effect, *value)),
        _ => None,
    }
}

fn status_duration_reduction(bonus: &BonusType) -> Option<(StatusEffect, f32)> {
    match bonus {
        BonusType::StatusDurationReductionPercentage(effect, value) => Some((*effect, *value)),
        _ => None,
    }
}

fn chance_on_attack(bonus: &BonusType) -> Option<(StatusEffect, f32)> {
    match bonus {
        BonusType::ChanceToInflictStatusOnAttackPercentage(effect, value) => Some((*effect, *value)),
        _ => None,
    }
}

fn chance_when_hit(bonus: &BonusType) -> Option<(StatusEffect, f32)> {
    match bonus {
        BonusType::ChanceToInflictStatusWhenHitPercentage(effect, value) => Some((*effect, *value)),
        _ => None,
    }
}

/// Not `EnumStackable::get_enum_value`, which reads every f32 bonus as 0.
pub fn snapshot_bonuses(snapshot: &StatusSnapshot) -> Vec<BonusType> {
    snapshot.bonuses_raw().into_iter().copied().collect()
}

fn effect_bonus_sum(bonuses: &[BonusType], effect: StatusEffect, pick: EffectBonus) -> f32 {
    bonuses
        .iter()
        .filter_map(pick)
        .filter(|(status, _)| *status == effect || *status == StatusEffect::AllStatusEffect)
        .map(|(_, value)| value)
        .sum()
}

fn item_chances(cfg: &StatusEffectWuxiaConfig, bonuses: &[BonusType], pick: EffectBonus) -> Vec<(StatusEffect, f32)> {
    let mut effects: Vec<StatusEffect> = vec![];
    for (effect, _) in bonuses.iter().filter_map(pick) {
        if !effects.contains(&effect) {
            effects.push(effect);
        }
    }
    if effects.contains(&StatusEffect::AllStatusEffect) {
        effects = configured_effects(cfg, |_| true).into_iter().map(|(effect, _)| effect).collect();
    }
    // A debuff needs a target element or stat, which no item bonus carries.
    effects
        .into_iter()
        .filter(|effect| !is_debuff(*effect))
        .map(|effect| (effect, effect_bonus_sum(bonuses, effect, pick)))
        .collect()
}

/// Sorted, as the config map has no stable order.
fn configured_effects(cfg: &StatusEffectWuxiaConfig, keep: impl Fn(&StatusEffectWuxiaEntry) -> bool) -> Vec<(StatusEffect, f32)> {
    let mut effects: Vec<(StatusEffect, f32)> = cfg
        .effects
        .iter()
        .filter(|(_, entry)| keep(entry))
        .filter_map(|(name, entry)| Some((StatusEffect::try_from_string(name).ok()?, entry.rate)))
        .collect();
    effects.sort_by_key(|(effect, _)| effect.value());
    effects
}

fn on_hit_source(cfg: &StatusEffectWuxiaConfig, effect: StatusEffect, rate: f32, hit_damage: u32) -> InflictSource {
    let magnitude = if matches!(effect, StatusEffect::Poisoned | StatusEffect::Burning) {
        ((hit_damage as f32 * cfg.dot_on_hit_damage_percent / 100.0).floor() as i32).max(1)
    } else {
        0
    };
    InflictSource {
        effect,
        rate,
        duration: None,
        magnitude,
        magnitude2: 0,
        guaranteed: false,
        rate_bonus_percent: 0.0,
        debuff_target: None,
    }
}

pub fn basic_attack_sources(
    cfg: &StatusEffectWuxiaConfig,
    attack_element: Element,
    attacker_bonuses: &[BonusType],
    hit_damage: u32,
) -> Vec<InflictSource> {
    let elemental = configured_effects(cfg, |entry| {
        entry.rate > 0.0 && entry.element.as_deref() == Some(attack_element.as_str())
    });
    elemental
        .into_iter()
        .chain(item_chances(cfg, attacker_bonuses, chance_on_attack))
        .map(|(effect, rate)| InflictSource {
            rate_bonus_percent: effect_bonus_sum(attacker_bonuses, effect, status_rate_bonus),
            ..on_hit_source(cfg, effect, rate, hit_damage)
        })
        .collect()
}

/// `bAddEffWhenHit`, aimed back at whoever dealt `damage_taken`.
pub fn when_hit_sources(cfg: &StatusEffectWuxiaConfig, bonuses: &[BonusType], damage_taken: u32) -> Vec<InflictSource> {
    item_chances(cfg, bonuses, chance_when_hit)
        .into_iter()
        .map(|(effect, rate)| on_hit_source(cfg, effect, rate, damage_taken))
        .collect()
}

fn debuff_target(entry: &SkillStatusOnHit) -> Option<DebuffTarget> {
    match entry.effect {
        StatusEffect::ResistDown => Element::try_from_string(entry.element.as_deref()?).ok().map(DebuffTarget::Element),
        StatusEffect::StatDown => DebuffStat::parse(entry.stat.as_deref()?).map(DebuffTarget::Stat),
        _ => None,
    }
}

pub fn skill_sources(_cfg: &StatusEffectWuxiaConfig, entries: &[&SkillStatusOnHit], attacker_bonuses: &[BonusType]) -> Vec<InflictSource> {
    entries
        .iter()
        .filter_map(|entry| {
            let debuff_target = debuff_target(entry);
            if is_debuff(entry.effect) && debuff_target.is_none() {
                warn!(
                    "Ignoring {:?} statusOnHit with element {:?} and stat {:?}",
                    entry.effect, entry.element, entry.stat
                );
                return None;
            }
            Some(InflictSource {
                effect: entry.effect,
                rate: entry.rate,
                duration: entry.duration,
                magnitude: entry.magnitude,
                magnitude2: entry.magnitude2,
                guaranteed: entry.guaranteed,
                rate_bonus_percent: effect_bonus_sum(attacker_bonuses, entry.effect, status_rate_bonus),
                debuff_target,
            })
        })
        .collect()
}

fn effect_element(cfg: &StatusEffectWuxiaConfig, effect: StatusEffect) -> Option<Element> {
    cfg.entry(effect.as_str())
        .and_then(|entry| entry.element.as_deref())
        .and_then(|element| Element::try_from_string(element).ok())
}

fn element_resistance(element: Option<Element>, bonuses: &[BonusType]) -> f32 {
    let Some(element) = element else {
        return 0.0;
    };
    bonuses
        .iter()
        .filter_map(|bonus| match bonus {
            BonusType::ResistanceDamageFromElementPercentage(resisted, value) if *resisted == element => Some(*value as f32),
            _ => None,
        })
        .sum()
}

/// In percent.
pub fn request_chance(
    cfg: &StatusEffectWuxiaConfig,
    request: &StatusInflictRequest,
    source: &InflictSource,
    target: &InflictTarget,
) -> f32 {
    let element = effect_element(cfg, source.effect);
    inflict_chance(
        cfg,
        &InflictChanceInput {
            effect: source.effect,
            source_rate: source.rate,
            attacker_rate_bonus_percent: source.rate_bonus_percent,
            attacker_level: request.attacker_level,
            target_level: target.level,
            attack_element: request.attack_element,
            target_element: target.element,
            element_resistance: element_resistance(element, target.bonuses),
            status_resistance: effect_bonus_sum(target.bonuses, source.effect, status_resistance),
            resistance_reduction: target.resistance_reduction.against(element),
            guaranteed: source.guaranteed,
            target_is_boss: target.is_boss,
            // The target's store rejects immune effects itself.
            target_is_immune: false,
        },
    )
}

fn resolve_source(
    cfg: &StatusEffectWuxiaConfig,
    request: &StatusInflictRequest,
    source: &InflictSource,
    target: &InflictTarget,
    rng: &mut fastrand::Rng,
) -> Option<StatusEffectApplication> {
    if !roll_inflict(request_chance(cfg, request, source, target), rng) {
        return None;
    }
    let duration_ms = effect_duration(
        cfg,
        source.effect,
        source.duration,
        0.0,
        effect_bonus_sum(target.bonuses, source.effect, status_duration_reduction),
        false,
        target.is_boss,
    );
    if duration_ms == 0 {
        return None;
    }
    let entry = cfg.entry(source.effect.as_str())?;
    let (magnitude, magnitude2) = match source.effect {
        StatusEffect::Slow if source.magnitude == 0 => (entry.speed_percent.unwrap_or_default(), entry.aspd_percent.unwrap_or_default()),
        StatusEffect::Weaken if source.magnitude == 0 => (entry.damage_percent.unwrap_or_default(), source.magnitude2),
        _ => (source.magnitude, source.magnitude2),
    };
    Some(StatusEffectApplication {
        effect: source.effect,
        duration_ms,
        magnitude,
        magnitude2,
        source_id: request.attacker_id,
        debuff_target: source.debuff_target,
    })
}

/// Only on the thread owning the target.
pub fn resolve_inflict(
    cfg: &StatusEffectWuxiaConfig,
    request: &StatusInflictRequest,
    target: &InflictTarget,
    rng: &mut fastrand::Rng,
) -> Vec<StatusEffectApplication> {
    request
        .sources
        .iter()
        .filter_map(|source| resolve_source(cfg, request, source, target, rng))
        .collect()
}

/// The speed is floored at a tenth so that no slow stops a unit for good.
fn stretched(value: u32, speed_percent: i32) -> u32 {
    let speed = 100i32.saturating_add(speed_percent).max(10);
    (value as f64 * 100.0 / speed as f64).round() as u32
}

pub fn slowed_walk_delay(speed: u16, effects: &ActiveStatusEffects) -> u16 {
    effects.get(StatusEffect::Slow).map_or(speed, |slow| {
        stretched(speed as u32, slow.magnitude).min(u16::MAX as u32) as u16
    })
}

pub fn slowed_aspd(aspd: f32, effects: &ActiveStatusEffects) -> f32 {
    effects
        .get(StatusEffect::Slow)
        .map_or(aspd, |slow| aspd + (200.0 - aspd) * slow.magnitude2 as f32 / 100.0)
}

pub fn slowed_delay_ms(ms: u32, effects: &ActiveStatusEffects) -> u32 {
    effects.get(StatusEffect::Slow).map_or(ms, |slow| stretched(ms, slow.magnitude2))
}

pub fn weakened_damage(damage: u32, effects: &ActiveStatusEffects) -> u32 {
    match effects.get(StatusEffect::Weaken) {
        Some(weaken) if damage > 0 => {
            let percent = 100i32.saturating_add(weaken.magnitude).max(0);
            ((damage as u64 * percent as u64 / 100).min(u32::MAX as u64) as u32).max(1)
        }
        _ => damage,
    }
}

/// An effect that cannot kill leaves 1 HP.
pub fn dot_damage_dealt(cfg: &StatusEffectWuxiaConfig, effect: StatusEffect, hp: u32, damage: u32) -> u32 {
    if cfg.entry(effect.as_str()).is_some_and(|entry| entry.can_kill) {
        damage
    } else {
        damage.min(hp.saturating_sub(1))
    }
}

pub fn effective_walk_delay(cfg: &StatusEffectWuxiaConfig, speed: u16, effects: &ActiveStatusEffects) -> u16 {
    let slowed = slowed_walk_delay(speed, effects) as u32;
    stretched(slowed, -effects.stat_down_percent(cfg, DebuffStat::Speed)).min(u16::MAX as u32) as u16
}

/// Applied before the debuffs; the client rounds in the same order.
pub fn move_mode_walk_delay(speed: u16, speed_percent: i32) -> u16 {
    stretched(speed as u32, speed_percent).min(u16::MAX as u32) as u16
}

pub fn effective_aspd(cfg: &StatusEffectWuxiaConfig, aspd: f32, effects: &ActiveStatusEffects) -> f32 {
    let slowed = slowed_aspd(aspd, effects);
    slowed - (200.0 - slowed) * effects.stat_down_percent(cfg, DebuffStat::Aspd) as f32 / 100.0
}

pub fn effective_delay_ms(cfg: &StatusEffectWuxiaConfig, ms: u32, effects: &ActiveStatusEffects) -> u32 {
    stretched(slowed_delay_ms(ms, effects), -effects.stat_down_percent(cfg, DebuffStat::Aspd))
}

pub fn apply_stat_down(cfg: &StatusEffectWuxiaConfig, snapshot: &mut StatusSnapshot, effects: &ActiveStatusEffects) {
    let lowered = |value: i16, stat: DebuffStat| (value as i32 * (100 - effects.stat_down_percent(cfg, stat))).div_euclid(100) as i16;
    snapshot.set_hit(lowered(snapshot.hit(), DebuffStat::Hit));
    snapshot.set_flee(lowered(snapshot.flee(), DebuffStat::Flee));
    snapshot.set_def(lowered(snapshot.def(), DebuffStat::Def));
}
