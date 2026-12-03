use models::enums::bonus::BonusType;
use models::enums::client_effect_icon::ClientEffectIcon;
use models::enums::status::StatusEffect;

use crate::server::model::status_effect::{ActiveStatusEffect, ActiveStatusEffects};

pub fn opt1_of(_effects: &ActiveStatusEffects) -> i16 {
    todo!("opt1_of")
}

pub fn opt2_of(_effects: &ActiveStatusEffects) -> i16 {
    todo!("opt2_of")
}

pub fn efst_of(_effect: StatusEffect) -> Option<ClientEffectIcon> {
    todo!("efst_of")
}

pub fn efst_vals(_active: &ActiveStatusEffect) -> [i32; 3] {
    todo!("efst_vals")
}

pub fn knockback_destination(
    _from: (u16, u16),
    _dir: (i8, i8),
    _cells: u8,
    _x_size: u16,
    _y_size: u16,
    _is_walkable: impl Fn(u16, u16) -> bool,
) -> (u16, u16) {
    todo!("knockback_destination")
}

pub fn knockback_dir(_attacker: (u16, u16), _target: (u16, u16)) -> Option<(i8, i8)> {
    todo!("knockback_dir")
}

pub fn knockback_immune(_is_boss: bool, _bonuses: &[BonusType]) -> bool {
    todo!("knockback_immune")
}

pub fn confused_destination(
    _current: (u16, u16),
    _requested: (u16, u16),
    _rng: &mut fastrand::Rng,
    _x_size: u16,
    _y_size: u16,
    _is_walkable: impl Fn(u16, u16) -> bool,
) -> Option<(u16, u16)> {
    todo!("confused_destination")
}
