use configuration::configuration::StatusEffectJx1Config;
use models::enums::element::Element;
use models::enums::status::StatusEffect;
use models::enums::{EnumWithMaskValueU8, EnumWithStringValue, WithMaskValueU8};

#[derive(WithMaskValueU8, Debug, Copy, Clone, PartialEq, Eq)]
pub enum StatusLock {
    #[mask_value = 1]
    NoMove,
    NoAttack,
    NoSkill,
}

pub fn locks_of(effect: StatusEffect) -> u8 {
    let no_move = StatusLock::NoMove.as_flag();
    let no_attack = StatusLock::NoAttack.as_flag();
    let no_skill = StatusLock::NoSkill.as_flag();
    match effect {
        StatusEffect::Stun | StatusEffect::Freeze => no_move | no_attack | no_skill,
        StatusEffect::Root => no_move,
        StatusEffect::Silence => no_skill,
        StatusEffect::Confuse => no_attack,
        _ => 0,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DebuffStat {
    Speed,
    Aspd,
    Hit,
    Flee,
    Def,
}

impl DebuffStat {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "Speed" => Some(DebuffStat::Speed),
            "Aspd" => Some(DebuffStat::Aspd),
            "Hit" => Some(DebuffStat::Hit),
            "Flee" => Some(DebuffStat::Flee),
            "Def" => Some(DebuffStat::Def),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DebuffTarget {
    Element(Element),
    Stat(DebuffStat),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StatusEffectApplication {
    pub effect: StatusEffect,
    pub duration_ms: u32,
    pub magnitude: i32,
    pub magnitude2: i32,
    pub source_id: u32,
    pub debuff_target: Option<DebuffTarget>,
}

/// The attacker's side only: the target's thread supplies the rest of the roll.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InflictSource {
    pub effect: StatusEffect,
    pub rate: f32,
    pub duration: Option<u32>,
    pub magnitude: i32,
    pub magnitude2: i32,
    pub guaranteed: bool,
    pub rate_bonus_percent: f32,
    pub debuff_target: Option<DebuffTarget>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StatusInflictRequest {
    pub target_id: u32,
    pub attacker_id: u32,
    pub attacker_level: u32,
    pub attack_element: Element,
    pub sources: Vec<InflictSource>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActiveStatusEffect {
    pub effect: StatusEffect,
    pub started_at: u128,
    pub expires_at: u128,
    pub magnitude: i32,
    pub magnitude2: i32,
    pub source_id: u32,
    pub next_tick_at: Option<u128>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActiveDebuff {
    pub effect: StatusEffect,
    pub target: DebuffTarget,
    pub source_id: u32,
    pub magnitude: i32,
    pub magnitude2: i32,
    pub started_at: u128,
    pub expires_at: u128,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyOutcome {
    Applied,
    Refreshed,
    RejectedImmune,
    RejectedZeroDuration,
    RejectedInvalid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispelKind {
    Control,
    Poison,
    Debuff,
}

impl DispelKind {
    fn covers(self, effect: StatusEffect) -> bool {
        use StatusEffect::*;
        match self {
            DispelKind::Control => matches!(effect, Stun | Root | Silence | Confuse | Freeze),
            DispelKind::Poison => matches!(effect, Poisoned | Burning),
            DispelKind::Debuff => matches!(effect, Slow | Weaken),
        }
    }
}

impl ActiveStatusEffect {
    fn take_strength_of(&mut self, application: StatusEffectApplication) {
        self.magnitude = application.magnitude;
        self.magnitude2 = application.magnitude2;
        self.source_id = application.source_id;
    }

    fn refresh(&mut self, application: StatusEffectApplication, expires_at: u128) {
        use StatusEffect::*;
        match self.effect {
            Stun | Freeze | Root | Silence | Confuse => {
                self.expires_at = self.expires_at.max(expires_at);
                return;
            }
            Slow | Weaken => {
                if application.magnitude.unsigned_abs() >= self.magnitude.unsigned_abs() {
                    self.take_strength_of(application);
                }
            }
            Poisoned | Burning => {
                if application.magnitude >= self.magnitude {
                    self.take_strength_of(application);
                }
            }
            _ => self.take_strength_of(application),
        }
        self.expires_at = expires_at;
    }
}

/// Unsynchronised on purpose: only the loop thread owning the unit may touch
/// it.
#[derive(Debug, Clone, Default)]
pub struct ActiveStatusEffects {
    active: Vec<ActiveStatusEffect>,
    immune_until: Vec<(StatusEffect, u128)>,
}

impl ActiveStatusEffects {
    pub fn apply(&mut self, application: StatusEffectApplication, cfg: &StatusEffectJx1Config, tick: u128) -> ApplyOutcome {
        if application.duration_ms == 0 {
            return ApplyOutcome::RejectedZeroDuration;
        }
        let effect = application.effect;
        if matches!(effect, StatusEffect::ResistDown | StatusEffect::StatDown) {
            todo!("debuff store");
        }
        if self.immune_until.iter().any(|(immune, until)| *immune == effect && tick < *until) {
            return ApplyOutcome::RejectedImmune;
        }
        let expires_at = tick + application.duration_ms as u128;
        if let Some(active) = self.active.iter_mut().find(|active| active.effect == effect) {
            active.refresh(application, expires_at);
            return ApplyOutcome::Refreshed;
        }
        let deals_damage_over_time = matches!(effect, StatusEffect::Poisoned | StatusEffect::Burning);
        self.active.push(ActiveStatusEffect {
            effect,
            started_at: tick,
            expires_at,
            magnitude: application.magnitude,
            magnitude2: application.magnitude2,
            source_id: application.source_id,
            next_tick_at: deals_damage_over_time.then(|| tick + cfg.dot_tick_ms as u128),
        });
        ApplyOutcome::Applied
    }

    /// Immunity runs from the expiry tick, however late this is called.
    pub fn expire(&mut self, cfg: &StatusEffectJx1Config, tick: u128) -> Vec<StatusEffect> {
        let expired = self.remove_where(cfg, |active| tick >= active.expires_at, |active| active.expires_at);
        self.immune_until.retain(|(_, until)| tick < *until);
        expired
    }

    pub fn remove_kind(&mut self, kind: DispelKind, cfg: &StatusEffectJx1Config, tick: u128) -> Vec<StatusEffect> {
        self.remove_where(cfg, |active| kind.covers(active.effect), |_| tick)
    }

    pub fn on_hit_by_element(&mut self, element: Element, cfg: &StatusEffectJx1Config, tick: u128) -> Vec<StatusEffect> {
        let breaks = |active: &ActiveStatusEffect| {
            cfg.entry(active.effect.as_str())
                .and_then(|entry| entry.break_on_element.as_deref())
                == Some(element.as_str())
        };
        self.remove_where(cfg, breaks, |_| tick)
    }

    fn remove_where(
        &mut self,
        cfg: &StatusEffectJx1Config,
        should_remove: impl Fn(&ActiveStatusEffect) -> bool,
        immunity_start: impl Fn(&ActiveStatusEffect) -> u128,
    ) -> Vec<StatusEffect> {
        let mut removed = vec![];
        let immune_until = &mut self.immune_until;
        self.active.retain(|active| {
            if !should_remove(active) {
                return true;
            }
            let immunity = cfg.entry(active.effect.as_str()).map_or(0, |entry| entry.immune);
            if immunity > 0 {
                immune_until.retain(|(effect, _)| *effect != active.effect);
                immune_until.push((active.effect, immunity_start(active) + immunity as u128));
            }
            removed.push(active.effect);
            false
        });
        removed
    }

    /// Call before `expire`, or the tick falling on the expiry is lost.
    pub fn due_dot_ticks(&mut self, cfg: &StatusEffectJx1Config, tick: u128) -> Vec<(StatusEffect, u32, u32)> {
        let interval = cfg.dot_tick_ms.max(1) as u128;
        let mut due = vec![];
        for active in &mut self.active {
            let Some(next_tick_at) = active.next_tick_at.as_mut() else {
                continue;
            };
            while *next_tick_at <= tick.min(active.expires_at) {
                due.push((active.effect, active.magnitude.max(1) as u32, active.source_id));
                *next_tick_at += interval;
            }
        }
        due
    }

    pub fn clear_all(&mut self) -> Vec<StatusEffect> {
        self.immune_until.clear();
        self.active.drain(..).map(|active| active.effect).collect()
    }

    pub fn active(&self) -> &[ActiveStatusEffect] {
        &self.active
    }

    pub fn is_active(&self, effect: StatusEffect) -> bool {
        self.get(effect).is_some()
    }

    pub fn get(&self, effect: StatusEffect) -> Option<&ActiveStatusEffect> {
        self.active.iter().find(|active| active.effect == effect)
    }

    pub fn debuffs(&self) -> &[ActiveDebuff] {
        todo!("debuffs")
    }

    pub fn has_debuff(&self, _effect: StatusEffect) -> bool {
        todo!("has_debuff")
    }

    pub fn debuff_expires_at(&self, _effect: StatusEffect) -> Option<u128> {
        todo!("debuff_expires_at")
    }

    pub fn resist_down_element(&self, _cfg: &StatusEffectJx1Config, _element: Element) -> f32 {
        todo!("resist_down_element")
    }

    pub fn resist_down_status(&self, _cfg: &StatusEffectJx1Config) -> f32 {
        todo!("resist_down_status")
    }

    pub fn stat_down_percent(&self, _cfg: &StatusEffectJx1Config, _stat: DebuffStat) -> i32 {
        todo!("stat_down_percent")
    }

    pub fn locks(&self) -> u8 {
        self.active.iter().fold(0, |locks, active| locks | locks_of(active.effect))
    }

    pub fn can_move(&self) -> bool {
        self.locks() & StatusLock::NoMove.as_flag() == 0
    }

    pub fn can_attack(&self) -> bool {
        self.locks() & StatusLock::NoAttack.as_flag() == 0
    }

    pub fn can_use_skill(&self) -> bool {
        self.locks() & StatusLock::NoSkill.as_flag() == 0
    }
}
