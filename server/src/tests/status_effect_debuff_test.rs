use configuration::configuration::SkillStatusOnHit;
use models::enums::EnumWithNumberValue;
use models::enums::bonus::BonusType;
use models::enums::element::Element;
use models::enums::skill_enums::SkillEnum;
use models::enums::status::StatusEffect;
use models::status_bonus::TemporaryStatusBonus;
use movement::{Movable, Movement};

use crate::server::game_loop::GAME_TICK_RATE;
use crate::server::map_instance_loop::{MAP_LOOP_TICK_RATE, MapInstanceLoop};
use crate::server::model::events::map_event::MapEvent;
use crate::server::model::status_effect::{
    ActiveStatusEffects, ApplyOutcome, DebuffStat, DebuffTarget, DispelKind, InflictSource, StatusEffectApplication, StatusInflictRequest,
};
use crate::server::service::status_effect_service::{
    InflictTarget, ResistanceReduction, apply_stat_down, basic_attack_sources, effective_aspd, effective_delay_ms, effective_walk_delay,
    request_chance, skill_sources,
};
use crate::tests::common;
use crate::tests::status_effect_client_test::{
    AT_CHAR, AT_MOB, MobScene, OTHER_CHAR_ID, SLOW, Seen, To, character_world, load_fov, map_service, mob_at, publish, sent,
};
use crate::tests::status_effect_test::{
    CHAR_ID, MOB_ID, MobWorld, T, World, aggressive_mob, application, cfg, idle_character, with_magnitude,
};

const RESIST_DOWN_ICON: i16 = 32;
const STAT_DOWN_ICON: i16 = 354;
const SOURCE_A: u32 = OTHER_CHAR_ID;
const SOURCE_B: u32 = OTHER_CHAR_ID + 1;

fn debuff(effect: StatusEffect, target: DebuffTarget, source_id: u32, magnitude: i32, duration_ms: u32) -> StatusEffectApplication {
    StatusEffectApplication {
        source_id,
        debuff_target: Some(target),
        ..with_magnitude(effect, duration_ms, magnitude)
    }
}

fn resist_down(element: Element, source_id: u32, magnitude: i32, magnitude2: i32) -> StatusEffectApplication {
    StatusEffectApplication {
        magnitude2,
        ..debuff(
            StatusEffect::ResistDown,
            DebuffTarget::Element(element),
            source_id,
            magnitude,
            8000,
        )
    }
}

fn stat_down(stat: DebuffStat, source_id: u32, magnitude: i32, duration_ms: u32) -> StatusEffectApplication {
    debuff(
        StatusEffect::StatDown,
        DebuffTarget::Stat(stat),
        source_id,
        magnitude,
        duration_ms,
    )
}

fn store(applications: &[StatusEffectApplication]) -> ActiveStatusEffects {
    let mut store = ActiveStatusEffects::default();
    for application in applications {
        store.apply(*application, &cfg(), T);
    }
    store
}

fn slow() -> StatusEffectApplication {
    StatusEffectApplication {
        magnitude2: -10,
        ..with_magnitude(StatusEffect::Slow, 8000, -30)
    }
}

fn icon_on(unit: u32, index: i16, remain: u32, val0: i32) -> Seen {
    Seen::IconOn {
        aid: unit,
        index,
        remain,
        val: [val0, 0, 0],
    }
}

// ---- A: model and config ----

#[test]
fn debuff_effect_ids() {
    assert_eq!(StatusEffect::Slow.value(), 23);
    assert_eq!(StatusEffect::Weaken.value(), 25);
    assert_eq!(StatusEffect::ResistDown.value(), 26);
    assert_eq!(StatusEffect::StatDown.value(), 27);
    assert_eq!(StatusEffect::AllStatusEffect.value(), 28);
}

fn on_hit(effect: StatusEffect, element: Option<&str>, stat: Option<&str>) -> SkillStatusOnHit {
    SkillStatusOnHit {
        level: 0,
        effect,
        rate: 20.0,
        duration: None,
        magnitude: 10,
        magnitude2: 5,
        guaranteed: false,
        element: element.map(str::to_string),
        stat: stat.map(str::to_string),
    }
}

fn targets_of(entries: &[SkillStatusOnHit]) -> Vec<(StatusEffect, Option<DebuffTarget>)> {
    skill_sources(&cfg(), &entries.iter().collect::<Vec<_>>(), &[])
        .iter()
        .map(|source| (source.effect, source.debuff_target))
        .collect()
}

#[test]
fn skill_sources_resist_down_target() {
    let entries = [
        on_hit(StatusEffect::ResistDown, Some("Water"), None),
        on_hit(StatusEffect::StatDown, None, Some("Speed")),
        on_hit(StatusEffect::StatDown, None, Some("Aspd")),
        on_hit(StatusEffect::StatDown, None, Some("Hit")),
        on_hit(StatusEffect::StatDown, None, Some("Flee")),
        on_hit(StatusEffect::StatDown, None, Some("Def")),
        on_hit(StatusEffect::Stun, Some("Water"), Some("Def")),
    ];
    let stat = |stat| (StatusEffect::StatDown, Some(DebuffTarget::Stat(stat)));
    assert_eq!(
        targets_of(&entries),
        vec![
            (StatusEffect::ResistDown, Some(DebuffTarget::Element(Element::Water))),
            stat(DebuffStat::Speed),
            stat(DebuffStat::Aspd),
            stat(DebuffStat::Hit),
            stat(DebuffStat::Flee),
            stat(DebuffStat::Def),
            (StatusEffect::Stun, None),
        ]
    );
}

#[test]
fn skill_sources_drops_invalid_debuff() {
    let entries = [
        on_hit(StatusEffect::StatDown, None, None),
        on_hit(StatusEffect::StatDown, None, Some("Luck")),
        on_hit(StatusEffect::ResistDown, None, Some("Def")),
        on_hit(StatusEffect::ResistDown, Some("Banana"), None),
        on_hit(StatusEffect::Stun, None, None),
    ];
    assert_eq!(targets_of(&entries), vec![(StatusEffect::Stun, None)]);
}

// ---- B: the debuff store ----

#[test]
fn resist_down_stacks_to_cap() {
    let store = store(&[
        resist_down(Element::Water, SOURCE_A, 30, 30),
        resist_down(Element::Water, SOURCE_B, 30, 30),
    ]);
    assert_eq!(store.debuffs().len(), 2);
    assert_eq!(store.resist_down_element(&cfg(), Element::Water), 50.0);
    assert_eq!(store.resist_down_status(&cfg()), 50.0);
    assert_eq!(store.resist_down_element(&cfg(), Element::Fire), 0.0);
}

#[test]
fn same_source_debuff_refreshes() {
    let mut store = ActiveStatusEffects::default();
    assert_eq!(
        store.apply(resist_down(Element::Water, SOURCE_A, 20, 4), &cfg(), T),
        ApplyOutcome::Applied
    );
    assert_eq!(
        store.apply(resist_down(Element::Water, SOURCE_A, 10, 2), &cfg(), T + 500),
        ApplyOutcome::Refreshed
    );
    assert_eq!(store.debuffs().len(), 1);
    assert_eq!(store.resist_down_element(&cfg(), Element::Water), 10.0);
    assert_eq!(store.resist_down_status(&cfg()), 2.0);
    assert_eq!(store.debuff_expires_at(StatusEffect::ResistDown), Some(T + 8500));
    assert_eq!((store.debuffs()[0].started_at, store.debuffs()[0].source_id), (T, SOURCE_A));
}

#[test]
fn stat_down_per_stat_totals() {
    let store = store(&[
        stat_down(DebuffStat::Def, SOURCE_A, 20, 1000),
        stat_down(DebuffStat::Speed, SOURCE_A, 20, 3000),
    ]);
    let total = |stat| store.stat_down_percent(&cfg(), stat);
    assert_eq!((total(DebuffStat::Def), total(DebuffStat::Speed)), (20, 20));
    assert_eq!(
        (total(DebuffStat::Aspd), total(DebuffStat::Hit), total(DebuffStat::Flee)),
        (0, 0, 0)
    );
    assert!(store.has_debuff(StatusEffect::StatDown));
    assert!(!store.has_debuff(StatusEffect::ResistDown));
    assert_eq!(store.debuff_expires_at(StatusEffect::StatDown), Some(T + 3000));
    assert_eq!(store.debuff_expires_at(StatusEffect::ResistDown), None);
}

#[test]
fn negative_debuff_magnitude_is_zero() {
    let store = store(&[
        stat_down(DebuffStat::Def, SOURCE_A, -15, 1000),
        stat_down(DebuffStat::Def, SOURCE_B, 20, 1000),
        resist_down(Element::Water, SOURCE_A, -15, -15),
    ]);
    assert_eq!(store.stat_down_percent(&cfg(), DebuffStat::Def), 20);
    assert_eq!(store.resist_down_element(&cfg(), Element::Water), 0.0);
    assert_eq!(store.resist_down_status(&cfg()), 0.0);
}

#[test]
fn debuff_without_target_rejected() {
    let mut store = ActiveStatusEffects::default();
    for effect in [StatusEffect::ResistDown, StatusEffect::StatDown] {
        assert_eq!(
            store.apply(with_magnitude(effect, 1000, 10), &cfg(), T),
            ApplyOutcome::RejectedInvalid
        );
    }
    assert!(store.debuffs().is_empty() && store.active().is_empty());
}

#[test]
fn debuff_mismatched_target_or_zero_duration_rejected() {
    let mut store = ActiveStatusEffects::default();
    let wrong = debuff(
        StatusEffect::ResistDown,
        DebuffTarget::Stat(DebuffStat::Def),
        SOURCE_A,
        10,
        1000,
    );
    assert_eq!(store.apply(wrong, &cfg(), T), ApplyOutcome::RejectedInvalid);
    let wrong = debuff(StatusEffect::StatDown, DebuffTarget::Element(Element::Fire), SOURCE_A, 10, 1000);
    assert_eq!(store.apply(wrong, &cfg(), T), ApplyOutcome::RejectedInvalid);
    assert_eq!(
        store.apply(stat_down(DebuffStat::Def, SOURCE_A, 10, 0), &cfg(), T),
        ApplyOutcome::RejectedZeroDuration
    );
    assert!(store.debuffs().is_empty() && store.active().is_empty());
}

#[test]
fn expire_reports_debuff_kind_once() {
    let mut store = store(&[
        stat_down(DebuffStat::Def, SOURCE_A, 10, 1000),
        stat_down(DebuffStat::Def, SOURCE_B, 10, 1000),
        stat_down(DebuffStat::Speed, SOURCE_A, 10, 1000),
        resist_down(Element::Water, SOURCE_A, 10, 5),
    ]);
    assert_eq!(store.expire(&cfg(), T + 999), vec![]);
    assert_eq!(store.expire(&cfg(), T + 1000), vec![StatusEffect::StatDown]);
    assert!(!store.has_debuff(StatusEffect::StatDown));
    assert!(store.has_debuff(StatusEffect::ResistDown));
    assert_eq!(store.expire(&cfg(), T + 8000), vec![StatusEffect::ResistDown]);
    assert!(store.debuffs().is_empty());
}

fn every_kind() -> ActiveStatusEffects {
    store(&[
        application(StatusEffect::Stun, 60_000),
        slow(),
        application(StatusEffect::Weaken, 60_000),
        stat_down(DebuffStat::Def, SOURCE_A, 10, 1000),
        stat_down(DebuffStat::Def, SOURCE_B, 10, 1000),
        resist_down(Element::Water, SOURCE_A, 10, 5),
    ])
}

#[test]
fn dispel_debuff_clears_all_debuffs() {
    use StatusEffect::*;
    let mut kept = every_kind();
    assert_eq!(kept.remove_kind(DispelKind::Control, &cfg(), T), vec![Stun]);
    assert_eq!(kept.remove_kind(DispelKind::Poison, &cfg(), T), vec![]);
    assert_eq!(kept.debuffs().len(), 3);

    let mut store = every_kind();
    assert_eq!(
        store.remove_kind(DispelKind::Debuff, &cfg(), T),
        vec![Slow, Weaken, StatDown, ResistDown]
    );
    assert!(store.debuffs().is_empty());
    assert!(store.is_active(Stun));
}

#[test]
fn clear_all_clears_debuffs() {
    use StatusEffect::*;
    let mut store = every_kind();
    assert_eq!(store.clear_all(), vec![Stun, Slow, Weaken, StatDown, ResistDown]);
    assert!(store.debuffs().is_empty() && store.active().is_empty());
}

// ---- C: what debuffs do ----

fn chance(effect: StatusEffect, bonuses: &[BonusType], debuffs: &[StatusEffectApplication]) -> f32 {
    let source = InflictSource {
        effect,
        rate: 20.0,
        duration: None,
        magnitude: 0,
        magnitude2: 0,
        guaranteed: false,
        rate_bonus_percent: 0.0,
        debuff_target: None,
    };
    let request = StatusInflictRequest {
        target_id: MOB_ID,
        attacker_id: CHAR_ID,
        attacker_level: 10,
        attack_element: Element::Neutral,
        sources: vec![source],
    };
    let target = InflictTarget {
        level: 10,
        element: Element::Neutral,
        is_boss: false,
        bonuses,
        resistance_reduction: ResistanceReduction::of(&cfg(), &store(debuffs)),
    };
    request_chance(&cfg(), &request, &source, &target)
}

fn assert_close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.01, "expected {expected}, got {actual}");
}

fn water_resistance(value: i8) -> [BonusType; 1] {
    [BonusType::ResistanceDamageFromElementPercentage(Element::Water, value)]
}

#[test]
fn resist_down_lowers_element_resistance() {
    let debuffs = [resist_down(Element::Water, SOURCE_A, 30, 0)];
    assert_close(chance(StatusEffect::Slow, &water_resistance(40), &[]), 20.0 * 100.0 / 140.0);
    assert_close(
        chance(StatusEffect::Slow, &water_resistance(40), &debuffs),
        20.0 * 100.0 / 110.0,
    );
}

#[test]
fn resist_down_floors_resistance_at_zero() {
    let resisting = [BonusType::ResistanceToStatusPercentage(StatusEffect::Stun, 10.0)];
    let debuffs = [resist_down(Element::Water, SOURCE_A, 0, 20)];
    let unresisted = chance(StatusEffect::Stun, &[], &[]);
    assert!(chance(StatusEffect::Stun, &resisting, &[]) < unresisted);
    assert_close(chance(StatusEffect::Stun, &resisting, &debuffs), unresisted);
}

#[test]
fn resist_down_other_element_no_effect() {
    let debuffs = [resist_down(Element::Fire, SOURCE_A, 30, 0)];
    assert_close(
        chance(StatusEffect::Slow, &water_resistance(40), &debuffs),
        chance(StatusEffect::Slow, &water_resistance(40), &[]),
    );
}

#[test]
fn character_inflict_uses_own_resist_down() {
    let inflicted = |debuffed: bool| {
        common::before_all();
        let mut character = idle_character();
        let resisting = BonusType::ResistanceToStatusPercentage(StatusEffect::Stun, 100.0);
        character
            .status
            .temporary_bonuses
            .add(TemporaryStatusBonus::with_passive_skill(resisting, 0, 1));
        let world = World::with_character(character);
        if debuffed {
            world.apply(resist_down(Element::Earth, SOURCE_A, 50, 50), T);
        }
        // With a roll above 90, only a certain hit lands.
        let seed = (0..).find(|seed| fastrand::Rng::with_seed(*seed).f32() > 0.9).unwrap();
        let request = StatusInflictRequest {
            target_id: CHAR_ID,
            attacker_id: MOB_ID,
            attacker_level: 50,
            attack_element: Element::Neutral,
            sources: vec![InflictSource {
                effect: StatusEffect::Stun,
                rate: 100.0,
                duration: None,
                magnitude: 0,
                magnitude2: 0,
                guaranteed: true,
                rate_bonus_percent: 0.0,
                debuff_target: None,
            }],
        };
        world.character(|server, character| {
            server
                .server_service()
                .character_inflict_status(server.state(), character, &request, &mut fastrand::Rng::with_seed(seed), T);
            character.status_effects.is_active(StatusEffect::Stun)
        })
    };
    assert!(!inflicted(false));
    assert!(inflicted(true));
}

#[test]
fn walk_delay_slow_then_stat_down() {
    let both = store(&[slow(), stat_down(DebuffStat::Speed, SOURCE_A, 20, 1000)]);
    assert_eq!(effective_walk_delay(&cfg(), 150, &both), 268);
    assert_eq!(effective_walk_delay(&cfg(), 150, &store(&[slow()])), 214);
    assert_eq!(effective_walk_delay(&cfg(), 150, &ActiveStatusEffects::default()), 150);
}

#[test]
fn aspd_stat_down() {
    let down = store(&[stat_down(DebuffStat::Aspd, SOURCE_A, 20, 1000)]);
    assert_eq!(effective_delay_ms(&cfg(), 1000, &down), 1250);
    assert_close(effective_aspd(&cfg(), 150.0, &down), 140.0);
    // Slow first: 150 - 50 * 0.1 = 145, then 145 - 55 * 0.2 = 134.
    let both = store(&[slow(), stat_down(DebuffStat::Aspd, SOURCE_A, 20, 1000)]);
    assert_close(effective_aspd(&cfg(), 150.0, &both), 134.0);
    assert_eq!(effective_delay_ms(&cfg(), 900, &both), 1250);
}

#[test]
fn apply_stat_down_hit_flee_def() {
    let mut snapshot = mob_at(50, 50, 0, 50).status.clone();
    snapshot.set_hit(105);
    snapshot.set_flee(75);
    snapshot.set_def(55);
    let down = store(&[
        stat_down(DebuffStat::Hit, SOURCE_A, 10, 1000),
        stat_down(DebuffStat::Flee, SOURCE_A, 20, 1000),
        stat_down(DebuffStat::Def, SOURCE_A, 10, 1000),
    ]);
    apply_stat_down(&cfg(), &mut snapshot, &down);
    assert_eq!((snapshot.hit(), snapshot.flee(), snapshot.def()), (94, 60, 49));
}

#[test]
fn mob_view_def_reduced_by_stat_down() {
    let dealt = |debuffed: bool| {
        common::before_all();
        let mut character = idle_character();
        character.status.str = 99;
        let world = World::with_character(character);
        let mut mob = mob_at(51, 50, 0, 100_000);
        mob.status.set_def(60);
        if debuffed {
            mob.status_effects.apply(stat_down(DebuffStat::Def, CHAR_ID, 50, 60_000), &cfg(), T);
        }
        publish(&world, mob);
        let view_def = world.map_instance.view().get_mob(MOB_ID).unwrap().status.def();
        assert_eq!(view_def, if debuffed { 30 } else { 60 });
        world.character(|server, character| {
            character.set_attack(MOB_ID, false, 0);
            server.server_service().character_attack(server.state(), T, character);
        });
        match &world.queued_map_events()[..] {
            [MapEvent::MobDamage(hit)] => hit.damage,
            other => panic!("expected one damage, got {other:?}"),
        }
    };
    let (healthy, debuffed) = (dealt(false), dealt(true));
    assert!(debuffed > healthy, "{debuffed} vs {healthy}");
}

#[test]
fn mob_walks_slower_with_stat_down() {
    let world = MobWorld::new(aggressive_mob(50, 50), None);
    world.apply(stat_down(DebuffStat::Speed, CHAR_ID, 20, 60_000), T);
    world.start_walking(T);
    let speed = world.mob(|mob| mob.status.speed());
    world.service.mobs_movement(world.map_instance.state_mut().as_mut(), T);
    let next = world.mob(|mob| mob.peek_movement().unwrap().move_at());
    let slowed = (speed as f64 * 100.0 / 80.0).round() as u16;
    assert_eq!(next, T + Movement::delay(slowed, false));
    assert_ne!(Movement::delay(slowed, false), Movement::delay(speed, false));
}

#[test]
fn mob_attack_delay_stretched_by_stat_down() {
    let world = MobWorld::new(aggressive_mob(50, 50), Some((51, 50)));
    world.apply(stat_down(DebuffStat::Aspd, CHAR_ID, 20, 60_000), T);
    let motion = world.mob(|mob| mob.atk_motion);
    world.act(T);
    let attacks: Vec<u32> = std::iter::from_fn(|| world.map_instance.task_queue().pop())
        .flatten()
        .filter_map(|event| match event {
            MapEvent::MobAttackCharacter(attack) => Some(attack.attack_motion),
            _ => None,
        })
        .collect();
    assert_eq!(attacks, vec![(motion as f64 * 100.0 / 80.0).round() as u32]);
}

#[test]
fn cold_bolt_inflicts_resist_down() {
    common::before_all();
    let mut character = idle_character();
    let skill = skills::skill_enums::to_object(SkillEnum::MgColdbolt, 10).unwrap();
    character.set_skill_in_use(Some(MOB_ID), T, skill);
    let world = World::with_character(character);
    publish(&world, mob_at(52, 50, 0, 100_000));
    world.character(|server, character| server.server_service().character_use_skill(server.state(), T + 100_000, character));

    let seed = (0..).find(|seed| fastrand::Rng::with_seed(*seed).f32() < 0.01).unwrap();
    world.map_instance.state_mut().status_rng = fastrand::Rng::with_seed(seed);
    let (sender, _notifications) = std::sync::mpsc::sync_channel(4096);
    let (service, _queue) = map_service(sender);
    for event in world.queued_map_events() {
        MapInstanceLoop::handle_event(&world.map_instance, &service, event, T + 100_000);
    }

    let state = world.map_instance.state_mut();
    let debuffs = state.mobs().get(&MOB_ID).unwrap().status_effects.debuffs();
    let found: Vec<_> = debuffs
        .iter()
        .map(|d| (d.effect, d.target, d.source_id, d.magnitude, d.magnitude2))
        .collect();
    let water = DebuffTarget::Element(Element::Water);
    assert_eq!(found, vec![(StatusEffect::ResistDown, water, CHAR_ID, 10, 5)]);
}

#[test]
fn item_all_status_effect_skips_debuffs() {
    let bonuses = [BonusType::ChanceToInflictStatusOnAttackPercentage(
        StatusEffect::AllStatusEffect,
        5.0,
    )];
    let effects: Vec<StatusEffect> = basic_attack_sources(&cfg(), Element::Holy, &bonuses, 100)
        .iter()
        .map(|source| source.effect)
        .collect();
    assert!(effects.contains(&StatusEffect::Stun), "{effects:?}");
    assert!(
        !effects.contains(&StatusEffect::ResistDown) && !effects.contains(&StatusEffect::StatDown),
        "{effects:?}"
    );
}

#[test]
fn char_snapshot_stat_down_speed() {
    let world = World::with_character(idle_character());
    let stats = || {
        world.character(|server, character| {
            let snapshot = server.server_service().character_snapshot(character, T);
            (snapshot.speed(), snapshot.aspd())
        })
    };
    let (speed, aspd) = stats();
    assert_eq!(speed, 150);
    world.apply(stat_down(DebuffStat::Speed, SOURCE_A, 20, 8000), T);
    assert_eq!(stats(), (188, aspd));
}

// ---- D: icons ----

#[test]
fn stat_down_efst_on_vals() {
    let world = character_world();
    world.apply(stat_down(DebuffStat::Speed, SOURCE_A, 20, 8000), T);
    assert_eq!(sent(&world), vec![(AT_CHAR, icon_on(CHAR_ID, STAT_DOWN_ICON, 8000, -20))]);
}

#[test]
fn stat_down_efst_resent_with_totals() {
    let world = character_world();
    world.apply(stat_down(DebuffStat::Speed, SOURCE_A, 20, 8000), T);
    sent(&world);
    world.apply(stat_down(DebuffStat::Speed, SOURCE_B, 15, 3000), T + 1000);
    assert_eq!(sent(&world), vec![(AT_CHAR, icon_on(CHAR_ID, STAT_DOWN_ICON, 7000, -35))]);
    world.apply(stat_down(DebuffStat::Aspd, SOURCE_B, 10, 3000), T + 1000);
    let both = Seen::IconOn {
        aid: CHAR_ID,
        index: STAT_DOWN_ICON,
        remain: 7000,
        val: [-35, -10, 0],
    };
    assert_eq!(sent(&world), vec![(AT_CHAR, both)]);
}

#[test]
fn resist_down_efst_on() {
    let world = character_world();
    world.apply(resist_down(Element::Water, SOURCE_A, 10, 5), T);
    assert_eq!(sent(&world), vec![(AT_CHAR, icon_on(CHAR_ID, RESIST_DOWN_ICON, 8000, 5))]);
    world.apply(resist_down(Element::Fire, SOURCE_B, 10, 7), T);
    assert_eq!(sent(&world), vec![(AT_CHAR, icon_on(CHAR_ID, RESIST_DOWN_ICON, 8000, 12))]);
}

#[test]
fn fov_entry_sends_debuff_efst() {
    let world = character_world();
    let mut mob = mob_at(52, 50, 0, 50);
    for application in [
        stat_down(DebuffStat::Speed, SOURCE_A, 20, 3000),
        stat_down(DebuffStat::Speed, SOURCE_B, 15, 5000),
        with_magnitude(StatusEffect::Slow, 3000, -30),
    ] {
        mob.status_effects.apply(application, &cfg(), T - 1000);
    }
    publish(&world, mob);
    let stand = Seen::Stand {
        aid: MOB_ID,
        opt1: 0,
        opt2: 0,
    };
    assert_eq!(
        load_fov(&world),
        vec![
            (To::Char(CHAR_ID), stand),
            (To::Char(CHAR_ID), icon_on(MOB_ID, SLOW, 2000, -30)),
            (To::Char(CHAR_ID), icon_on(MOB_ID, STAT_DOWN_ICON, 4000, -35)),
        ]
    );
}

#[test]
fn debuff_efst_off_only_when_last_entry_gone() {
    let off = |unit| Seen::IconOff {
        aid: unit,
        index: STAT_DOWN_ICON,
    };
    let applications = [
        stat_down(DebuffStat::Speed, SOURCE_A, 20, 1000),
        stat_down(DebuffStat::Speed, SOURCE_B, 15, 3000),
    ];

    let world = character_world();
    for application in applications {
        world.apply(application, T);
    }
    sent(&world);
    world.game_tick(T + 1000);
    assert_eq!(sent(&world), vec![(AT_CHAR, icon_on(CHAR_ID, STAT_DOWN_ICON, 2000, -15))]);
    world.game_tick(T + 3000);
    assert_eq!(sent(&world), vec![(AT_CHAR, off(CHAR_ID))]);

    let mob = MobScene::new();
    for application in applications {
        mob.apply(application, T);
    }
    mob.sent();
    mob.iterate(T + 1000);
    assert_eq!(mob.sent(), vec![(AT_MOB, icon_on(MOB_ID, STAT_DOWN_ICON, 2000, -15))]);
    mob.iterate(T + 3000);
    assert_eq!(mob.sent(), vec![(AT_MOB, off(MOB_ID))]);
}

#[test]
fn fov_skips_efst_under_one_tick() {
    let one_tick = GAME_TICK_RATE.max(MAP_LOOP_TICK_RATE) as u32;
    let icons_with = |remain: u32| {
        let world = character_world();
        let mut mob = mob_at(52, 50, 0, 50);
        mob.status_effects
            .apply(with_magnitude(StatusEffect::Slow, 1000 + remain, -30), &cfg(), T - 1000);
        publish(&world, mob);
        load_fov(&world)
            .into_iter()
            .map(|(_, packet)| packet)
            .filter(|packet| matches!(packet, Seen::IconOn { .. }))
            .collect::<Vec<_>>()
    };
    assert_eq!(icons_with(one_tick - 1), vec![]);
    assert_eq!(icons_with(one_tick), vec![icon_on(MOB_ID, SLOW, one_tick, -30)]);
}

#[test]
fn debuff_apply_expire_same_tick_order() {
    let world = character_world();
    world.apply_event(stat_down(DebuffStat::Speed, SOURCE_A, 20, 1));
    world.apply_event(StatusEffectApplication {
        duration_ms: 1,
        ..resist_down(Element::Water, SOURCE_A, 10, 5)
    });
    world.game_tick(T);
    world.game_tick(T + 40);
    let off = |index| Seen::IconOff { aid: CHAR_ID, index };
    let packets: Vec<Seen> = sent(&world).into_iter().map(|(_, packet)| packet).collect();
    assert_eq!(
        packets,
        vec![
            icon_on(CHAR_ID, STAT_DOWN_ICON, 1, -20),
            icon_on(CHAR_ID, RESIST_DOWN_ICON, 1, 5),
            off(STAT_DOWN_ICON),
            off(RESIST_DOWN_ICON),
        ]
    );
    assert!(world.character(|_, character| character.status_effects.debuffs().is_empty()));
}
