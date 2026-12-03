// The JX1 sources and numeric effects that call the rest of this API are not
// wired yet.
#![allow(dead_code)]

use configuration::configuration::StatusEffectJx1Config;
use models::enums::element::Element;
use models::enums::status::StatusEffect;
use models::enums::{EnumWithMaskValueU8, WithMaskValueU8};

#[derive(WithMaskValueU8, Debug, Copy, Clone, PartialEq, Eq)]
pub enum StatusLock {
    #[mask_value = 1]
    NoMove,
    NoAttack,
    NoSkill,
}

pub fn locks_of(_effect: StatusEffect) -> u8 {
    todo!("locks_of")
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StatusEffectApplication {
    pub effect: StatusEffect,
    pub duration_ms: u32,
    pub magnitude: i32,
    pub magnitude2: i32,
    pub source_id: u32,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyOutcome {
    Applied,
    Refreshed,
    RejectedImmune,
    RejectedZeroDuration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispelKind {
    Control,
    Poison,
    Debuff,
}

/// Unsynchronised on purpose: only the loop thread owning the unit may touch
/// it.
#[derive(Debug, Clone, Default)]
pub struct ActiveStatusEffects {
    active: Vec<ActiveStatusEffect>,
    immune_until: Vec<(StatusEffect, u128)>,
}

impl ActiveStatusEffects {
    pub fn apply(&mut self, _application: StatusEffectApplication, _cfg: &StatusEffectJx1Config, _tick: u128) -> ApplyOutcome {
        todo!("ActiveStatusEffects::apply")
    }

    pub fn expire(&mut self, _cfg: &StatusEffectJx1Config, _tick: u128) -> Vec<StatusEffect> {
        todo!("ActiveStatusEffects::expire")
    }

    pub fn remove_kind(&mut self, _kind: DispelKind, _cfg: &StatusEffectJx1Config, _tick: u128) -> Vec<StatusEffect> {
        todo!("ActiveStatusEffects::remove_kind")
    }

    pub fn on_hit_by_element(&mut self, _element: Element, _cfg: &StatusEffectJx1Config, _tick: u128) -> Vec<StatusEffect> {
        todo!("ActiveStatusEffects::on_hit_by_element")
    }

    pub fn clear_all(&mut self) {
        todo!("ActiveStatusEffects::clear_all")
    }

    pub fn is_active(&self, _effect: StatusEffect) -> bool {
        todo!("ActiveStatusEffects::is_active")
    }

    pub fn get(&self, _effect: StatusEffect) -> Option<&ActiveStatusEffect> {
        todo!("ActiveStatusEffects::get")
    }

    pub fn locks(&self) -> u8 {
        todo!("ActiveStatusEffects::locks")
    }

    pub fn can_move(&self) -> bool {
        todo!("ActiveStatusEffects::can_move")
    }

    pub fn can_attack(&self) -> bool {
        todo!("ActiveStatusEffects::can_attack")
    }

    pub fn can_use_skill(&self) -> bool {
        todo!("ActiveStatusEffects::can_use_skill")
    }
}
