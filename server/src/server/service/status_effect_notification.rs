use configuration::configuration::StatusEffectConfig;
use models::enums::action::ActionType;
use models::enums::bonus::BonusType;
use models::enums::cell::CellType;
use models::enums::client_effect_icon::ClientEffectIcon;
use models::enums::status::StatusEffect;
use models::enums::{EnumWithMaskValueU16, EnumWithNumberValue};
use packets::packets::{
    Packet, PacketZcJxMoveMode, PacketZcJxStamina, PacketZcMsgStateChange, PacketZcMsgStateChangeNoTimer, PacketZcPosture,
    PacketZcStateChange,
};

use crate::server::game_loop::GAME_TICK_RATE;
use crate::server::map_instance_loop::MAP_LOOP_TICK_RATE;
use crate::server::model::move_mode::{MoveMode, Posture};
use crate::server::model::status_effect::{ActiveStatusEffect, ActiveStatusEffects, DebuffStat, is_debuff};
use crate::server::state::character::Character;
use crate::util::coordinate;
use crate::util::packet::{NotifyAct, build_notify_act};

/// An icon this close to its end can reach a new viewer after its OFF.
pub const EFST_MIN_REMAIN_MS: u128 = if GAME_TICK_RATE > MAP_LOOP_TICK_RATE {
    GAME_TICK_RATE
} else {
    MAP_LOOP_TICK_RATE
};

const OPT1_FREEZE: i16 = 2;
const OPT1_STUN: i16 = 3;
const OPT2_POISON: i16 = 0x1;
const OPT2_SILENCE: i16 = 0x4;
const OPT2_CONFUSE: i16 = 0x8;
const OPTION_RIDING: i32 = 0x20;

/// RO direction order, starting north and turning counterclockwise.
const DIRS: [(i32, i32); 8] = [(0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1), (1, 0), (1, 1)];
const CONFUSED_MAX_CELLS: u16 = 5;

pub fn opt1_of(effects: &ActiveStatusEffects) -> i16 {
    if effects.is_active(StatusEffect::Freeze) {
        OPT1_FREEZE
    } else if effects.is_active(StatusEffect::Stun) {
        OPT1_STUN
    } else {
        0
    }
}

pub fn opt2_of(effects: &ActiveStatusEffects) -> i16 {
    [
        (StatusEffect::Poisoned, OPT2_POISON),
        (StatusEffect::Silence, OPT2_SILENCE),
        (StatusEffect::Confuse, OPT2_CONFUSE),
    ]
    .into_iter()
    .filter(|(effect, _)| effects.is_active(*effect))
    .fold(0, |bits, (_, bit)| bits | bit)
}

pub fn opts_of(effects: &ActiveStatusEffects) -> (i16, i16) {
    (opt1_of(effects), opt2_of(effects))
}

/// Unit state outside the status effects that `ZC_STATE_CHANGE` also carries.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnitOptions {
    pub effect_state: i32,
    pub pk_mode: bool,
}

pub fn character_unit_options(character: &Character) -> UnitOptions {
    UnitOptions {
        effect_state: if character.move_mode.mounted { OPTION_RIDING } else { 0 },
        pk_mode: character.move_mode.pk_mode,
    }
}

pub fn state_change_packet(packetver: u32, unit_id: u32, (opt1, opt2): (i16, i16), options: UnitOptions) -> Vec<u8> {
    let mut packet = PacketZcStateChange::new(packetver);
    packet.set_aid(unit_id);
    packet.set_body_state(opt1);
    packet.set_health_state(opt2);
    packet.set_effect_state(options.effect_state);
    packet.set_is_pkmode_on(options.pk_mode);
    packet.fill_raw();
    packet.raw
}

pub fn stamina_packet(packetver: u32, stamina: u16, max_stamina: u16) -> Vec<u8> {
    let mut packet = PacketZcJxStamina::new(packetver);
    packet.set_stamina(stamina);
    packet.set_max_stamina(max_stamina);
    packet.fill_raw();
    packet.raw
}

pub fn move_mode_packet(packetver: u32, unit_id: u32, move_mode: &MoveMode, speed_percent: i32) -> Vec<u8> {
    let mut packet = PacketZcJxMoveMode::new(packetver);
    packet.set_aid(unit_id);
    packet.set_pk_mode(move_mode.pk_mode as u8);
    packet.set_mounted(move_mode.mounted as u8);
    packet.set_walking(move_mode.walking as u8);
    packet.set_speed_percent(speed_percent.clamp(i16::MIN as i32, i16::MAX as i32) as i16);
    packet.fill_raw();
    packet.raw
}

pub fn posture_packet(packetver: u32, unit_id: u32, posture: Posture) -> Vec<u8> {
    let mut packet = PacketZcPosture::new(packetver);
    packet.set_aid(unit_id);
    packet.set_posture(posture.value());
    packet.fill_raw();
    packet.raw
}

pub fn efst_on_packet(packetver: u32, unit_id: u32, index: i16, expires_at: u128, val: [i32; 3], tick: u128) -> Option<Vec<u8>> {
    let remain_ms = u32::try_from(expires_at.saturating_sub(tick)).unwrap_or(u32::MAX);
    if remain_ms == 0 {
        return None;
    }
    let mut packet = PacketZcMsgStateChange::new(packetver);
    packet.set_index(index);
    packet.set_aid(unit_id);
    packet.set_state(true);
    packet.set_remain_ms(remain_ms);
    packet.set_val(val);
    packet.fill_raw();
    Some(packet.raw)
}

fn efst_off_packet(packetver: u32, unit_id: u32, effect: StatusEffect) -> Option<Vec<u8>> {
    let icon = efst_of(effect)?;
    let mut packet = PacketZcMsgStateChangeNoTimer::new(packetver);
    packet.set_index(icon.value() as i16);
    packet.set_aid(unit_id);
    packet.set_state(false);
    packet.fill_raw();
    Some(packet.raw)
}

#[derive(Debug, Clone, Copy)]
pub enum StoreChange<'a> {
    /// Applied or refreshed.
    Applied(StatusEffect),
    Removed(&'a [StatusEffect]),
}

#[allow(clippy::too_many_arguments)]
pub fn status_change_packets(
    cfg: &StatusEffectConfig,
    packetver: u32,
    unit_id: u32,
    options: UnitOptions,
    opts_before: (i16, i16),
    effects: &ActiveStatusEffects,
    change: StoreChange,
    tick: u128,
) -> Vec<Vec<u8>> {
    let mut packets = vec![];
    let opts = opts_of(effects);
    if opts != opts_before {
        packets.push(state_change_packet(packetver, unit_id, opts, options));
    }
    match change {
        StoreChange::Applied(effect) => packets.extend(
            icon_of(cfg, effects, effect)
                .and_then(|(index, expires_at, val)| efst_on_packet(packetver, unit_id, index, expires_at, val, tick)),
        ),
        // A debuff with entries left keeps its icon, with the new totals.
        StoreChange::Removed(removed) => packets.extend(removed.iter().filter_map(|effect| match icon_of(cfg, effects, *effect) {
            Some((index, expires_at, val)) => efst_on_packet(packetver, unit_id, index, expires_at, val, tick),
            None => efst_off_packet(packetver, unit_id, *effect),
        })),
    }
    packets
}

pub fn efst_of(effect: StatusEffect) -> Option<ClientEffectIcon> {
    match effect {
        StatusEffect::Slow => Some(ClientEffectIcon::DecAgi),
        StatusEffect::Root => Some(ClientEffectIcon::Anklesnare),
        StatusEffect::Weaken => Some(ClientEffectIcon::Weakness),
        StatusEffect::Burning => Some(ClientEffectIcon::Burnt),
        StatusEffect::ResistDown => Some(ClientEffectIcon::Brokenarmor),
        StatusEffect::StatDown => Some(ClientEffectIcon::Marshofabyss),
        _ => None,
    }
}

pub fn efst_vals(active: &ActiveStatusEffect) -> [i32; 3] {
    [active.magnitude, active.magnitude2, 0]
}

fn debuff_vals(cfg: &StatusEffectConfig, effects: &ActiveStatusEffects, effect: StatusEffect) -> [i32; 3] {
    if effect == StatusEffect::ResistDown {
        return [effects.resist_down_status(cfg) as i32, 0, 0];
    }
    let lowered = |stat| -effects.stat_down_percent(cfg, stat);
    [lowered(DebuffStat::Speed), lowered(DebuffStat::Aspd), 0]
}

/// `(index, expires_at, val)`; a debuff has one icon for all its entries.
fn icon_of(cfg: &StatusEffectConfig, effects: &ActiveStatusEffects, effect: StatusEffect) -> Option<(i16, u128, [i32; 3])> {
    let index = efst_of(effect)?.value() as i16;
    if is_debuff(effect) {
        let expires_at = effects.debuff_expires_at(effect)?;
        return Some((index, expires_at, debuff_vals(cfg, effects, effect)));
    }
    let active = effects.get(effect)?;
    Some((index, active.expires_at, efst_vals(active)))
}

/// `(index, expires_at, val)` of each client icon the unit shows.
pub fn active_efsts(cfg: &StatusEffectConfig, effects: &ActiveStatusEffects) -> Vec<(i16, u128, [i32; 3])> {
    effects
        .active()
        .iter()
        .map(|active| active.effect)
        .chain([StatusEffect::ResistDown, StatusEffect::StatDown])
        .filter_map(|effect| icon_of(cfg, effects, effect))
        .collect()
}

/// A number over the unit, without the flinch of a hit.
pub fn dot_damage_packet(packetver: u32, unit_id: u32, damage: u32) -> Vec<u8> {
    build_notify_act(
        packetver,
        NotifyAct {
            gid: unit_id,
            target_gid: unit_id,
            damage: i32::try_from(damage).unwrap_or(i32::MAX),
            count: 1,
            action: ActionType::AttackNomotion.value() as u8,
            ..Default::default()
        },
    )
}

pub fn walkable_in(cells: &[u16], x_size: u16) -> impl Fn(u16, u16) -> bool + '_ {
    move |x, y| {
        cells
            .get(coordinate::get_cell_index_of(x, y, x_size))
            .is_some_and(|cell| cell & CellType::Walkable.as_flag() != 0)
    }
}

fn offset_cell(from: (u16, u16), offset: (i32, i32), x_size: u16, y_size: u16) -> Option<(u16, u16)> {
    let x = u16::try_from(from.0 as i32 + offset.0).ok()?;
    let y = u16::try_from(from.1 as i32 + offset.1).ok()?;
    (x < x_size && y < y_size).then_some((x, y))
}

/// `from` when the first cell of the line is already blocked.
pub fn knockback_destination(
    from: (u16, u16),
    dir: (i8, i8),
    cells: u8,
    x_size: u16,
    y_size: u16,
    is_walkable: impl Fn(u16, u16) -> bool,
) -> (u16, u16) {
    let mut current = from;
    for _ in 0..cells {
        match offset_cell(current, (dir.0 as i32, dir.1 as i32), x_size, y_size) {
            Some(next) if is_walkable(next.0, next.1) => current = next,
            _ => break,
        }
    }
    current
}

pub fn knockback_dir(attacker: (u16, u16), target: (u16, u16)) -> Option<(i8, i8)> {
    let signum = |from: u16, to: u16| (to as i32 - from as i32).signum() as i8;
    let dir = (signum(attacker.0, target.0), signum(attacker.1, target.1));
    (dir != (0, 0)).then_some(dir)
}

pub fn knockback_immune(is_boss: bool, bonuses: &[BonusType]) -> bool {
    is_boss || bonuses.contains(&BonusType::EnableNoKnockback)
}

/// As far as the requested walk, in the first open direction from a random one.
pub fn confused_destination(
    current: (u16, u16),
    requested: (u16, u16),
    rng: &mut fastrand::Rng,
    x_size: u16,
    y_size: u16,
    is_walkable: impl Fn(u16, u16) -> bool,
) -> Option<(u16, u16)> {
    let distance = current.0.abs_diff(requested.0).max(current.1.abs_diff(requested.1));
    let distance = distance.clamp(1, CONFUSED_MAX_CELLS) as i32;
    let start = rng.u8(0..8) as usize;
    (0..DIRS.len())
        .map(|turn| DIRS[(start + turn) % DIRS.len()])
        .filter_map(|(x, y)| offset_cell(current, (x * distance, y * distance), x_size, y_size))
        .find(|(x, y)| is_walkable(*x, *y))
}
