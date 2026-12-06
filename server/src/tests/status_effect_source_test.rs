use std::sync::mpsc::sync_channel;
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::Duration;

use configuration::configuration::SkillStatusOnHit;
use models::enums::bonus::BonusType;
use models::enums::cell::CellType;
use models::enums::element::Element;
use models::enums::skill_enums::SkillEnum;
use models::enums::status::StatusEffect;
use models::enums::{EnumWithMaskValueU16, EnumWithNumberValue};
use models::status_bonus::TemporaryStatusBonus;
use movement::{Movable, Movement};
use packets::packets::{PacketZcNotifyAct, PacketZcNotifyActShortDamage, PacketZcNotifyActSpDamage, PacketZcParChange};
use rathena_script_lang_interpreter::lang::compiler::{Compiler, DebugFlag as CompilerDebugFlag};
use rathena_script_lang_interpreter::lang::vm::Vm;

use crate::server::map_instance_loop::MapInstanceLoop;
use crate::server::model::action::Damage;
use crate::server::model::events::client_notification::Notification;
use crate::server::model::events::game_event::{CharacterApplyStatusEffect, GameEvent};
use crate::server::model::events::map_event::{MapEvent, MapInspection, MobAttackCharacter};
use crate::server::model::map::Map;
use crate::server::model::map_instance::MapInstance;
use crate::server::model::map_item::MapItems;
use crate::server::model::status_effect::{ActiveStatusEffects, InflictSource, StatusEffectApplication, StatusInflictRequest};
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::script::bonus::BonusScriptHandler;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::map_instance_service::MapInstanceService;
use crate::server::service::mob_service::MobService;
use crate::server::service::status_effect_service::{
    InflictTarget, basic_attack_sources, dot_damage_dealt, effect_duration, request_chance, resolve_inflict, skill_sources, slowed_aspd,
    slowed_delay_ms, slowed_walk_delay, snapshot_bonuses, weakened_damage,
};
use crate::server::service::status_service::StatusService;
use crate::server::state::character::Character;
use crate::server::state::mob::Mob;
use crate::tests::common;
use crate::tests::common::assert_helper::parse_packet;
use crate::tests::common::{create_mpsc, test_script_vm};
use crate::tests::status_effect_test::{
    CHAR_ID, MOB_ID, MobWorld, RunningMapInstance, T, World, aggressive_mob, application, cfg, idle_character, start_casting,
    with_magnitude,
};

fn source(effect: StatusEffect, rate: f32) -> InflictSource {
    InflictSource {
        effect,
        rate,
        duration: None,
        magnitude: 0,
        magnitude2: 0,
        guaranteed: false,
        rate_bonus_percent: 0.0,
        debuff_target: None,
    }
}

/// P = 100 whatever the seed, unless the target is immune.
fn certain(effect: StatusEffect) -> InflictSource {
    InflictSource {
        guaranteed: true,
        ..source(effect, 1000.0)
    }
}

fn request(target_id: u32, attacker_id: u32, sources: Vec<InflictSource>) -> StatusInflictRequest {
    StatusInflictRequest {
        target_id,
        attacker_id,
        attacker_level: 10,
        attack_element: Element::Neutral,
        sources,
    }
}

fn on_mob(sources: Vec<InflictSource>) -> StatusInflictRequest {
    request(MOB_ID, CHAR_ID, sources)
}

fn on_character(sources: Vec<InflictSource>) -> StatusInflictRequest {
    request(CHAR_ID, MOB_ID, sources)
}

fn target(bonuses: &[BonusType]) -> InflictTarget<'_> {
    InflictTarget {
        level: 10,
        element: Element::Neutral,
        is_boss: false,
        bonuses,
        resistance_reduction: Default::default(),
    }
}

fn resolve(sources: Vec<InflictSource>, target: &InflictTarget) -> Vec<StatusEffectApplication> {
    resolve_inflict(&cfg(), &on_mob(sources), target, &mut fastrand::Rng::with_seed(67))
}

fn damage(target_id: u32, attacker_id: u32, amount: u32, element: Element) -> Damage {
    Damage {
        target_id,
        attacker_id,
        damage: amount,
        attacked_at: T,
        damage_motion: 480,
        element,
    }
}

fn passive(character: &mut Character, bonus: BonusType) {
    common::before_all();
    character
        .status
        .temporary_bonuses
        .add(TemporaryStatusBonus::with_passive_skill(bonus, 0, 1));
}

fn character_with(bonus: BonusType) -> Character {
    let mut character = idle_character();
    passive(&mut character, bonus);
    character
}

trait WorldActions {
    fn hp(&self) -> u32;
    fn is_affected(&self, effect: StatusEffect) -> bool;
    fn hit(&self, amount: u32, element: Element, tick: u128);
    fn inflict(&self, sources: Vec<InflictSource>, tick: u128);
    fn attack_mob(&self) -> Vec<MapEvent>;
}

impl WorldActions for World {
    fn hp(&self) -> u32 {
        self.character(|_, character| character.status.hp())
    }

    fn is_affected(&self, effect: StatusEffect) -> bool {
        self.character(|_, character| character.status_effects.is_active(effect))
    }

    fn hit(&self, amount: u32, element: Element, tick: u128) {
        self.server
            .add_to_next_tick(GameEvent::CharacterDamage(damage(CHAR_ID, MOB_ID, amount, element)));
        self.game_tick(tick);
    }

    fn inflict(&self, sources: Vec<InflictSource>, tick: u128) {
        self.server
            .add_to_next_tick(GameEvent::CharacterInflictStatus(on_character(sources)));
        self.game_tick(tick);
    }

    /// The map events one basic attack queues, all in the same batch.
    fn attack_mob(&self) -> Vec<MapEvent> {
        self.character(|server, character| {
            character.set_attack(MOB_ID, false, 0);
            server.server_service().character_attack(server.state(), T, character);
        });
        let batch = self.map_instance.task_queue().pop().unwrap_or_default();
        assert!(self.queued_map_events().is_empty(), "events split over several ticks");
        batch
    }
}

trait MobActions {
    fn sturdy(hp: u32) -> MobWorld;
    fn is_affected(&self, effect: StatusEffect) -> bool;
    fn hit(&self, amount: u32, element: Element);
    fn iterate(&self, tick: u128);
    fn map_events(&self) -> Vec<MapEvent>;
    fn server_events(&self) -> Vec<GameEvent>;
}

impl MobActions for MobWorld {
    fn sturdy(hp: u32) -> MobWorld {
        let mut mob = aggressive_mob(50, 50);
        mob.set_hp(hp);
        MobWorld::new(mob, None)
    }

    fn is_affected(&self, effect: StatusEffect) -> bool {
        self.mob(|mob| mob.status_effects.is_active(effect))
    }

    fn hit(&self, amount: u32, element: Element) {
        self.handle(MapEvent::MobDamage(damage(MOB_ID, CHAR_ID, amount, element)), T);
    }

    fn iterate(&self, tick: u128) {
        MapInstanceLoop::mobs_iteration(&self.map_instance, &self.service, tick);
    }

    fn map_events(&self) -> Vec<MapEvent> {
        let queue = self.map_instance.task_queue();
        std::iter::from_fn(|| queue.pop()).flatten().collect()
    }

    fn server_events(&self) -> Vec<GameEvent> {
        std::iter::from_fn(|| self.server_task_queue.pop()).flatten().collect()
    }
}

// ---- A: bonus ----

fn script_bonuses(script: &str) -> Vec<BonusType> {
    let compiled = Compiler::compile_script(
        "status_effect_source".to_string(),
        script,
        "../native_functions_list.txt",
        CompilerDebugFlag::None.value(),
    )
    .unwrap()
    .pop()
    .unwrap();
    let handler = BonusScriptHandler {
        bonuses: RwLock::new(vec![]),
    };
    let vm: Arc<Vm> = test_script_vm();
    Vm::repl(vm, &compiled, Box::new(&handler), vec![]).unwrap();
    handler.bonuses.into_inner().unwrap()
}

#[test]
fn status_effect_source_bonus_ids_roundtrip() {
    let stun = StatusEffect::Stun.value() as i32;
    let all = StatusEffect::AllStatusEffect.value() as i32;
    let cases = [
        (
            BonusType::StatusRateBonusPercentage(StatusEffect::Stun, 20.0),
            (145, stun, 2000),
        ),
        (
            BonusType::StatusDurationReductionPercentage(StatusEffect::AllStatusEffect, -12.5),
            (146, all, -1250),
        ),
        (
            BonusType::ChanceToInflictStatusWhenHitPercentage(StatusEffect::Stun, 3.5),
            (147, stun, 350),
        ),
    ];
    for (bonus, expected) in cases {
        let data = bonus.serialize_to_sc_data();
        assert_eq!(data, expected, "{bonus:?}");
        let read = BonusType::deserialize_from_sc_data(data.0, data.1, data.2).unwrap();
        // PartialEq ignores the value of these variants.
        assert_eq!(format!("{read:?}"), format!("{bonus:?}"));
    }
    let unchanged = [
        (
            BonusType::ChanceToInflictStatusToSelfOnAttackPercentage(StatusEffect::Stun, 1.0),
            86,
        ),
        (BonusType::ResistanceToStatusPercentage(StatusEffect::Stun, 1.0), 89),
        (BonusType::DoubleCastSkillIdChancePercentage(1, 1), 144),
    ];
    for (bonus, id) in unchanged {
        assert_eq!(bonus.serialize_to_sc_data().0, id, "{bonus:?}");
    }
}

#[test]
fn status_effect_source_baddeffwhenhit_mapping() {
    let bonuses = script_bonuses("bonus2 bAddEffWhenHit,Eff_Stun,500; bonus2 bAddEff,Eff_Stun,400;");
    assert!(
        matches!(
            bonuses[..],
            [
                BonusType::ChanceToInflictStatusWhenHitPercentage(StatusEffect::Stun, when_hit),
                BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Stun, on_attack),
            ] if when_hit == 5.0 && on_attack == 4.0
        ),
        "{bonuses:?}"
    );
}

// ---- B: sources, resolution, numbers, DoT ----

#[test]
fn status_effect_source_element_sources() {
    let cfg = cfg();
    let sources = |element| basic_attack_sources(&cfg, element, &[], 100);
    let effects = |element| sources(element).iter().map(|s| (s.effect, s.rate)).collect::<Vec<_>>();
    assert_eq!(effects(Element::Earth), vec![(StatusEffect::Stun, 5.0)]);
    assert_eq!(effects(Element::Water), vec![(StatusEffect::Slow, 5.0)]);
    assert_eq!(effects(Element::Wind), vec![(StatusEffect::Poisoned, 5.0)]);
    assert_eq!(effects(Element::Fire), vec![(StatusEffect::Burning, 5.0)]);
    assert_eq!(effects(Element::Neutral), vec![]);
    assert_eq!(effects(Element::Holy), vec![]);
    assert_eq!(sources(Element::Earth), vec![source(StatusEffect::Stun, 5.0)]);
}

#[test]
fn status_effect_source_item_sources_and_dot_magnitude() {
    let cfg = cfg();
    let bonuses = [BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Stun, 7.0)];
    let burning = |magnitude| InflictSource {
        magnitude,
        ..source(StatusEffect::Burning, 5.0)
    };
    assert_eq!(
        basic_attack_sources(&cfg, Element::Fire, &bonuses, 200),
        vec![burning(6), source(StatusEffect::Stun, 7.0)]
    );
    assert_eq!(basic_attack_sources(&cfg, Element::Fire, &bonuses, 10)[0], burning(1));

    let poison = [BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Poisoned, 9.0)];
    assert_eq!(
        basic_attack_sources(&cfg, Element::Neutral, &poison, 1000),
        vec![InflictSource {
            magnitude: 30,
            ..source(StatusEffect::Poisoned, 9.0)
        }]
    );
}

#[test]
fn status_effect_source_rate_bonus_sum() {
    let cfg = cfg();
    let bonuses = [
        BonusType::StatusRateBonusPercentage(StatusEffect::Stun, 20.0),
        BonusType::StatusRateBonusPercentage(StatusEffect::AllStatusEffect, 10.0),
        BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Stun, 7.0),
    ];
    let rate_bonuses = |sources: Vec<InflictSource>| sources.iter().map(|s| (s.effect, s.rate_bonus_percent)).collect::<Vec<_>>();
    assert_eq!(
        rate_bonuses(basic_attack_sources(&cfg, Element::Water, &bonuses, 100)),
        vec![(StatusEffect::Slow, 10.0), (StatusEffect::Stun, 30.0)]
    );

    let entry = |effect| SkillStatusOnHit {
        level: 0,
        effect,
        rate: 44.0,
        duration: Some(2500),
        magnitude: 3,
        magnitude2: 4,
        guaranteed: true,
        element: None,
        stat: None,
    };
    let entries = [entry(StatusEffect::Stun), entry(StatusEffect::Slow)];
    let copied = |effect, rate_bonus_percent| InflictSource {
        effect,
        rate: 44.0,
        duration: Some(2500),
        magnitude: 3,
        magnitude2: 4,
        guaranteed: true,
        rate_bonus_percent,
        debuff_target: None,
    };
    assert_eq!(
        skill_sources(&cfg, &entries.iter().collect::<Vec<_>>(), &bonuses),
        vec![copied(StatusEffect::Stun, 30.0), copied(StatusEffect::Slow, 10.0)]
    );
}

#[test]
fn status_effect_source_resolve_hit_and_miss() {
    let duration = effect_duration(&cfg(), StatusEffect::Stun, None, 0.0, 0.0, false, false);
    assert_eq!(
        resolve(vec![certain(StatusEffect::Stun)], &target(&[])),
        vec![StatusEffectApplication {
            effect: StatusEffect::Stun,
            duration_ms: duration,
            magnitude: 0,
            magnitude2: 0,
            source_id: CHAR_ID,
            debuff_target: None,
        }]
    );
    assert_eq!(resolve(vec![source(StatusEffect::Stun, 0.0)], &target(&[])), vec![]);
    let effects: Vec<StatusEffect> = resolve(
        vec![
            certain(StatusEffect::Slow),
            source(StatusEffect::Root, 0.0),
            certain(StatusEffect::Stun),
        ],
        &target(&[]),
    )
    .iter()
    .map(|app| app.effect)
    .collect();
    assert_eq!(effects, vec![StatusEffect::Slow, StatusEffect::Stun]);
}

#[test]
fn status_effect_source_resolve_boss() {
    let boss = InflictTarget {
        is_boss: true,
        ..target(&[])
    };
    assert_eq!(resolve(vec![certain(StatusEffect::Stun)], &boss), vec![]);
    let slow = resolve(vec![certain(StatusEffect::Slow)], &boss);
    assert_eq!((slow.len(), slow[0].duration_ms), (1, 1500));
}

#[test]
fn status_effect_source_resolve_uses_target_resistance() {
    let cfg = cfg();
    let stun = source(StatusEffect::Stun, 20.0);
    let chance = |bonuses: &[BonusType], source: &InflictSource| request_chance(&cfg, &on_mob(vec![*source]), source, &target(bonuses));
    let close = |actual: f32, expected: f32| assert!((actual - expected).abs() < 0.01, "{actual} != {expected}");
    close(chance(&[], &stun), 20.0);
    let resisting = [BonusType::ResistanceToStatusPercentage(StatusEffect::Stun, 50.0)];
    close(chance(&resisting, &stun), 13.333);
    let resisting_all = [BonusType::ResistanceToStatusPercentage(StatusEffect::AllStatusEffect, 50.0)];
    close(chance(&resisting_all, &stun), 13.333);
    // Stun's element is Earth.
    let element_resisting = [BonusType::ResistanceDamageFromElementPercentage(Element::Earth, 50)];
    close(chance(&element_resisting, &stun), 13.333);
    let other_element = [BonusType::ResistanceDamageFromElementPercentage(Element::Fire, 50)];
    close(chance(&other_element, &stun), 20.0);
    let boosted = InflictSource {
        rate_bonus_percent: 50.0,
        ..stun
    };
    close(chance(&[], &boosted), 30.0);
}

#[test]
fn status_effect_source_resolve_duration_reduction() {
    for effect in [StatusEffect::Stun, StatusEffect::AllStatusEffect] {
        let bonuses = [BonusType::StatusDurationReductionPercentage(effect, 100.0)];
        let stun = resolve(vec![certain(StatusEffect::Stun)], &target(&bonuses));
        assert_eq!(stun[0].duration_ms, 750, "{effect:?}");
    }
    // An effect without a configured duration is not applied at all.
    assert_eq!(resolve(vec![certain(StatusEffect::Curse)], &target(&[])), vec![]);
}

#[test]
fn status_effect_source_resolve_default_magnitudes() {
    let magnitudes = |source| {
        let app = resolve(vec![source], &target(&[]))[0];
        (app.magnitude, app.magnitude2)
    };
    assert_eq!(magnitudes(certain(StatusEffect::Slow)), (-30, -10));
    assert_eq!(magnitudes(certain(StatusEffect::Weaken)), (-20, 0));
    let stronger = |effect| InflictSource {
        magnitude: -50,
        ..certain(effect)
    };
    assert_eq!(magnitudes(stronger(StatusEffect::Slow)).0, -50);
    assert_eq!(magnitudes(stronger(StatusEffect::Weaken)).0, -50);
}

fn store(app: StatusEffectApplication) -> ActiveStatusEffects {
    let mut store = ActiveStatusEffects::default();
    store.apply(app, &cfg(), T);
    store
}

fn slow() -> StatusEffectApplication {
    StatusEffectApplication {
        magnitude: -30,
        magnitude2: -10,
        ..application(StatusEffect::Slow, 3000)
    }
}

fn weaken() -> StatusEffectApplication {
    with_magnitude(StatusEffect::Weaken, 60_000, -20)
}

#[test]
fn status_effect_source_numeric_modifiers() {
    let none = ActiveStatusEffects::default();
    let slowed = store(slow());
    assert_eq!(slowed_walk_delay(150, &slowed), 214);
    assert_eq!(slowed_walk_delay(150, &none), 150);
    assert!((slowed_aspd(150.0, &slowed) - 145.0).abs() < 0.001);
    assert_eq!(slowed_aspd(150.0, &none), 150.0);
    assert_eq!(slowed_delay_ms(1000, &slowed), 1111);
    assert_eq!(slowed_delay_ms(1000, &none), 1000);
    let weakened = store(weaken());
    assert_eq!(weakened_damage(100, &weakened), 80);
    assert_eq!(weakened_damage(1, &weakened), 1);
    assert_eq!(weakened_damage(0, &weakened), 0);
    assert_eq!(weakened_damage(100, &none), 100);

    // A slow of 100% or more must not stop time.
    let frozen_slow = store(StatusEffectApplication {
        magnitude: -200,
        magnitude2: -200,
        ..slow()
    });
    assert_eq!(slowed_walk_delay(150, &frozen_slow), 1500);
    assert_eq!(slowed_delay_ms(1000, &frozen_slow), 10_000);
}

#[test]
fn status_effect_source_dot_tick_count() {
    let cfg = cfg();
    let mut store = store(StatusEffectApplication {
        source_id: 9,
        ..with_magnitude(StatusEffect::Poisoned, 5000, 7)
    });
    let tick = (StatusEffect::Poisoned, 7, 9);
    assert_eq!(store.due_dot_ticks(&cfg, T + 999), vec![]);
    assert_eq!(store.due_dot_ticks(&cfg, T + 1000), vec![tick]);
    assert_eq!(store.due_dot_ticks(&cfg, T + 5000), vec![tick; 4]);
    assert_eq!(store.due_dot_ticks(&cfg, T + 9000), vec![]);

    let mut burning = ActiveStatusEffects::default();
    burning.apply(application(StatusEffect::Burning, 2000), &cfg, T);
    burning.apply(application(StatusEffect::Stun, 2000), &cfg, T);
    assert_eq!(burning.due_dot_ticks(&cfg, T + 60_000), vec![(StatusEffect::Burning, 1, 0); 2]);
}

#[test]
fn status_effect_source_dot_partial_and_refresh() {
    let cfg = cfg();
    let mut partial = store(with_magnitude(StatusEffect::Poisoned, 4500, 7));
    assert_eq!(partial.due_dot_ticks(&cfg, T + 60_000).len(), 4);

    let mut refreshed = store(with_magnitude(StatusEffect::Poisoned, 3000, 7));
    assert_eq!(refreshed.due_dot_ticks(&cfg, T + 1000).len(), 1);
    refreshed.apply(with_magnitude(StatusEffect::Poisoned, 3000, 7), &cfg, T + 1500);
    assert_eq!(refreshed.due_dot_ticks(&cfg, T + 1999), vec![]);
    assert_eq!(refreshed.due_dot_ticks(&cfg, T + 2000).len(), 1);
    // Ticks at 3000 and 4000; the refreshed effect ends at 4500.
    assert_eq!(refreshed.due_dot_ticks(&cfg, T + 60_000).len(), 2);
}

// ---- C: character attacks mob ----

fn frost_diver_world() -> World {
    common::before_all();
    let mut character = idle_character();
    let skill = skills::skill_enums::to_object(SkillEnum::MgFrostdiver, 10).unwrap();
    character.set_skill_in_use(Some(MOB_ID), T, skill);
    let world = World::with_character(character);
    world.publish_mob(52, 50);
    world
}

#[test]
fn status_effect_source_skill_status_on_hit_queued() {
    let freeze = vec![source(StatusEffect::Freeze, 65.0)];
    let world = frost_diver_world();
    let used = world.character(|server, character| {
        let service = server.server_service();
        let target = server.state().map_item_snapshot(MOB_ID, character.current_map_name(), 0);
        let mob_status = service.get_target_status(server.state(), character, Some(MOB_ID), T);
        let source_status = service.character_snapshot(character, T);
        service
            .skill_service()
            .do_use_skill(character, target, &source_status, mob_status.as_ref(), T + 100_000)
            .expect("skill was not used")
    });
    assert_eq!(used.status_on_hit, freeze);
    assert_eq!(used.to_damage().element, Element::Water);

    let world = frost_diver_world();
    world.character(|server, character| server.server_service().character_use_skill(server.state(), T + 100_000, character));
    let batch = world.map_instance.task_queue().pop().unwrap_or_default();
    match &batch[..] {
        [MapEvent::MobDamage(hit), MapEvent::MobInflictStatus(inflict)] => {
            assert_eq!(hit.element, Element::Water);
            assert_eq!(
                *inflict,
                StatusInflictRequest {
                    target_id: MOB_ID,
                    attacker_id: CHAR_ID,
                    attacker_level: 50,
                    attack_element: Element::Water,
                    sources: freeze,
                }
            );
        }
        other => panic!("expected damage then inflict, got {other:?}"),
    }
}

/// Unarmed against a Poring, the damage has no random part.
fn brawler() -> Character {
    let mut character = idle_character();
    character.status.str = 99;
    character
}

fn shown_damage(notifications: &[Notification]) -> Vec<i32> {
    let packetver = GlobalConfigService::instance().packetver();
    notifications
        .iter()
        .filter_map(|notification| match notification {
            Notification::Area(area) => Some(parse_packet(area.serialized_packet(), packetver)),
            Notification::Char(_) => None,
        })
        .flatten()
        .filter_map(|packet| {
            let packet = packet.as_any();
            packet
                .downcast_ref::<PacketZcNotifyActShortDamage>()
                .map(|p| p.damage as i32)
                .or_else(|| packet.downcast_ref::<PacketZcNotifyAct>().map(|p| p.damage))
                .or_else(|| packet.downcast_ref::<PacketZcNotifyActSpDamage>().map(|p| p.damage))
        })
        .collect()
}

#[test]
fn status_effect_source_weaken_reduces_character_damage() {
    let dealt = |weakened: bool| {
        common::before_all();
        let world = World::with_character(brawler());
        world.publish_mob(51, 50);
        if weakened {
            world.apply(weaken(), T);
        }
        let amount = match &world.attack_mob()[..] {
            [MapEvent::MobDamage(hit)] => hit.damage,
            other => panic!("expected one damage, got {other:?}"),
        };
        assert_eq!(shown_damage(&world.sent()), vec![amount as i32]);
        amount
    };
    let healthy = dealt(false);
    assert!(healthy > 10, "{healthy}");
    assert_eq!(dealt(true), healthy * 80 / 100);
}

#[test]
fn status_effect_source_slow_character_walk() {
    let world = World::with_character(idle_character());
    let stats = || {
        world.character(|server, character| {
            let snapshot = server.server_service().character_snapshot(character, T);
            (snapshot.speed(), snapshot.aspd())
        })
    };
    let (speed, aspd) = stats();
    assert_eq!(speed, 150);
    world.apply(slow(), T);
    let (slowed_speed, slowed_attack_speed) = stats();
    assert_eq!(slowed_speed, 214);
    assert!((slowed_attack_speed - (aspd - (200.0 - aspd) * 0.1)).abs() < 0.001);

    world.walk(T);
    let next_step = || world.character(|_, character| character.peek_movement().unwrap().move_at());
    let first = T + Movement::delay(214, false);
    assert_eq!(next_step(), first);
    world.movement_tick(first);
    assert_eq!(next_step(), first + Movement::delay(214, false));
}

// ---- D: being hit ----

#[test]
fn status_effect_source_character_inflict_handler() {
    let world = World::with_character(character_with(BonusType::ResistanceToStatusPercentage(
        StatusEffect::Stun,
        100.0,
    )));
    world.inflict(vec![source(StatusEffect::Stun, 0.0)], T);
    assert!(!world.is_affected(StatusEffect::Stun));
    world.inflict(vec![certain(StatusEffect::Stun)], T + 40);
    assert!(world.is_affected(StatusEffect::Stun));
    world.character(|_, character| {
        assert_eq!(character.status_effects.get(StatusEffect::Stun).unwrap().source_id, MOB_ID);
    });
    world.server.add_to_next_tick(GameEvent::CharacterInflictStatus(request(
        CHAR_ID + 1,
        MOB_ID,
        vec![certain(StatusEffect::Root)],
    )));
    world.game_tick(T + 80);
    assert!(!world.is_affected(StatusEffect::Root));
}

#[test]
fn status_effect_source_freeze_breaks_on_fire_damage() {
    let world = World::with_character(idle_character());
    world.apply(application(StatusEffect::Freeze, 60_000), T);
    world.hit(10, Element::Water, T);
    assert!(world.is_affected(StatusEffect::Freeze));
    world.hit(10, Element::Fire, T + 40);
    assert!(!world.is_affected(StatusEffect::Freeze));
    assert_eq!(world.hp(), 80);

    let mob = MobWorld::sturdy(1000);
    mob.apply(application(StatusEffect::Freeze, 60_000), T);
    mob.hit(10, Element::Water);
    assert!(mob.is_affected(StatusEffect::Freeze));
    mob.hit(10, Element::Fire);
    assert!(!mob.is_affected(StatusEffect::Freeze));
}

#[test]
fn status_effect_source_when_hit_reflects_to_mob() {
    let when_hit = BonusType::ChanceToInflictStatusWhenHitPercentage(StatusEffect::Stun, 50.0);
    let reflected = |amount| {
        let world = World::with_character(character_with(when_hit));
        world.hit(amount, Element::Earth, T);
        world
            .queued_map_events()
            .into_iter()
            .filter_map(|event| match event {
                MapEvent::MobInflictStatus(request) => Some(request),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        reflected(10),
        vec![StatusInflictRequest {
            target_id: MOB_ID,
            attacker_id: CHAR_ID,
            attacker_level: 50,
            attack_element: Element::Neutral,
            sources: vec![source(StatusEffect::Stun, 50.0)],
        }]
    );
    assert_eq!(reflected(100), vec![]);
}

fn sent_hp(notifications: &[Notification]) -> Vec<i32> {
    let packetver = GlobalConfigService::instance().packetver();
    notifications
        .iter()
        .filter_map(|notification| match notification {
            Notification::Char(char) => Some(parse_packet(char.serialized_packet(), packetver)),
            Notification::Area(_) => None,
        })
        .flatten()
        .filter_map(|packet| {
            packet
                .as_any()
                .downcast_ref::<PacketZcParChange>()
                // SP_HP
                .filter(|packet| packet.var_id == 5)
                .map(|packet| packet.count)
        })
        .collect()
}

#[test]
fn status_effect_source_dead_character_ignores_damage() {
    let world = World::with_character(idle_character());
    world.hit(100, Element::Neutral, T);
    assert_eq!(sent_hp(&world.sent()), vec![0]);
    world.hit(10, Element::Neutral, T + 40);
    assert_eq!(sent_hp(&world.sent()), Vec::<i32>::new());
}

fn brute(element: Element) -> Mob {
    let mut mob = aggressive_mob(50, 50);
    mob.status.set_element(element);
    mob.atk1 = 100;
    mob.atk2 = 100;
    mob
}

fn mob_attack(world: &MobWorld, tick: u128) -> MobAttackCharacter {
    world.act(tick);
    world
        .map_events()
        .into_iter()
        .find_map(|event| match event {
            MapEvent::MobAttackCharacter(attack) => Some(attack),
            _ => None,
        })
        .expect("mob did not attack")
}

#[test]
fn status_effect_source_mob_weaken_and_slow() {
    let healthy = MobWorld::new(brute(Element::Earth), Some((51, 50)));
    let (atk_delay, atk_motion, speed) = healthy.mob(|mob| (mob.atk_delay, mob.atk_motion, mob.status.speed()));
    let level = GlobalConfigService::instance().get_mob(healthy.mob(|mob| mob.mob_id) as i32).level as u32;
    let attack = mob_attack(&healthy, T);
    assert_eq!((attack.damage, attack.attack_motion, attack.level), (100, atk_motion, level));
    assert_eq!(attack.element, Element::Earth);

    let weakened = MobWorld::new(brute(Element::Earth), Some((51, 50)));
    weakened.apply(weaken(), T);
    assert_eq!(mob_attack(&weakened, T).damage, 80);

    let slowed = MobWorld::new(brute(Element::Earth), Some((51, 50)));
    slowed.apply(slow(), T);
    let attack = mob_attack(&slowed, T);
    let slowed_ms = |ms: u32| (ms as f32 * 100.0 / 90.0).round() as u32;
    assert_eq!(attack.attack_motion, slowed_ms(atk_motion));
    assert_eq!(
        slowed.mob(|mob| mob.timing.get_canattack_tick()),
        T + slowed_ms(atk_delay) as u128
    );

    let walking = MobWorld::new(aggressive_mob(50, 50), None);
    walking.apply(slow(), T);
    walking.start_walking(T + 10);
    walking.iterate(T + 10);
    let next_step = walking.mob(|mob| mob.movements.last().unwrap().move_at());
    let slowed_speed = (speed as f32 * 100.0 / 70.0).round() as u16;
    assert_eq!(next_step, T + 10 + Movement::delay(slowed_speed, false));
}

// ---- E: damage over time ----

fn poisoned(duration_ms: u32, magnitude: i32) -> StatusEffectApplication {
    with_magnitude(StatusEffect::Poisoned, duration_ms, magnitude)
}

#[test]
fn status_effect_source_character_dot_no_interrupt() {
    common::before_all();
    let mut character = idle_character();
    character.set_movement(vec![Movement::new(51, 50, T + 60_000)]);
    start_casting(&mut character);
    character.set_pending_skill(MOB_ID, SkillEnum::MgFirebolt.id(), 1);
    let world = World::with_character(character);
    world.apply(poisoned(5000, 10), T);
    world.sent();

    for step in 1..=5 {
        world.game_tick(T + step * 1000);
    }

    assert_eq!(world.hp(), 50);
    assert_eq!(sent_hp(&world.sent()), vec![90, 80, 70, 60, 50]);
    world.character(|_, character| {
        assert_eq!(character.movements().len(), 1);
        assert!(character.has_pending_skill());
        assert!(character.skill_in_use.as_ref().is_some_and(|skill| skill.used_at_tick.is_none()));
        assert_eq!(character.timing.get_canmove_tick(), 0);
    });
}

#[test]
fn status_effect_source_character_dot_can_kill() {
    let mut character = idle_character();
    character.status.hp = 5;
    common::before_all();
    let world = World::with_character(character);
    world.apply(poisoned(5000, 7), T);
    world.apply(application(StatusEffect::Silence, 60_000), T);
    world.game_tick(T + 1000);
    assert_eq!(world.hp(), 0);
    world.character(|_, character| {
        assert_eq!(character.status_effects.locks(), 0);
        assert!(!character.status_effects.is_active(StatusEffect::Poisoned));
    });

    let mut spares = cfg();
    assert_eq!(dot_damage_dealt(&spares, StatusEffect::Poisoned, 5, 7), 7);
    spares.effects.get_mut("Poisoned").unwrap().can_kill = false;
    assert_eq!(dot_damage_dealt(&spares, StatusEffect::Poisoned, 5, 7), 4);
    assert_eq!(dot_damage_dealt(&spares, StatusEffect::Poisoned, 1, 7), 0);
    assert_eq!(dot_damage_dealt(&spares, StatusEffect::Poisoned, 100, 7), 7);
}

// ---- invariants ----

#[test]
fn status_effect_source_invariant_basic_attack_queues_inflict_after_damage() {
    let on_attack = BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Stun, 50.0);
    let world = World::with_character(character_with(on_attack));
    world.publish_mob(51, 50);
    match &world.attack_mob()[..] {
        [MapEvent::MobDamage(hit), MapEvent::MobInflictStatus(inflict)] => {
            assert_eq!(hit.element, Element::Neutral);
            assert_eq!(
                *inflict,
                StatusInflictRequest {
                    target_id: MOB_ID,
                    attacker_id: CHAR_ID,
                    attacker_level: 50,
                    attack_element: Element::Neutral,
                    sources: vec![source(StatusEffect::Stun, 50.0)],
                }
            );
        }
        other => panic!("expected damage then inflict, got {other:?}"),
    }

    let world = World::with_character(idle_character());
    world.publish_mob(51, 50);
    let events = world.attack_mob();
    assert!(matches!(&events[..], [MapEvent::MobDamage(_)]), "{events:?}");
}

#[test]
fn status_effect_source_invariant_attacker_never_touches_mob_store() {
    let on_attack = BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Stun, 50.0);
    let world = World::with_character(character_with(on_attack));
    world.publish_mob(51, 50);
    let mob_locks = || world.map_instance.state().get_mob(MOB_ID).unwrap().status_effects.locks();
    let events = world.attack_mob();
    world.game_tick(T + 40);
    assert_eq!(mob_locks(), 0);

    let (sender, notifications) = sync_channel::<Notification>(64);
    let service = MapInstanceService::new(
        sender.clone(),
        GlobalConfigService::instance(),
        MobService::new(sender, GlobalConfigService::instance()),
        Arc::new(TasksQueue::new()),
    );
    for event in events {
        let event = match event {
            MapEvent::MobInflictStatus(request) => MapEvent::MobInflictStatus(StatusInflictRequest {
                sources: vec![certain(StatusEffect::Stun)],
                ..request
            }),
            other => other,
        };
        MapInstanceLoop::handle_event(&world.map_instance, &service, event, T + 40);
    }
    drop(notifications);
    assert!(
        world
            .map_instance
            .state()
            .get_mob(MOB_ID)
            .unwrap()
            .status_effects
            .is_active(StatusEffect::Stun)
    );
}

#[test]
fn status_effect_source_invariant_mob_attack_queues_inflict_after_damage() {
    let world = MobWorld::new(brute(Element::Earth), Some((51, 50)));
    let level = mob_attack(&world, T).level;
    let attack = mob_attack(&world, T + 60_000);
    world.handle(MapEvent::MobAttackCharacter(attack), T + 60_000);

    let batches: Vec<Vec<GameEvent>> = std::iter::from_fn(|| world.server_task_queue.pop())
        .filter(|batch| !batch.is_empty())
        .collect();
    assert_eq!(batches.len(), 1, "{batches:?}");
    match &batches[0][..] {
        [GameEvent::CharacterDamage(hit), GameEvent::CharacterInflictStatus(inflict)] => {
            assert_eq!(hit.element, Element::Earth);
            assert_eq!(
                *inflict,
                StatusInflictRequest {
                    target_id: CHAR_ID,
                    attacker_id: MOB_ID,
                    attacker_level: level,
                    attack_element: Element::Earth,
                    sources: vec![source(StatusEffect::Stun, 5.0)],
                }
            );
        }
        other => panic!("expected damage then inflict, got {other:?}"),
    }
}

#[test]
fn status_effect_source_invariant_inflict_after_lethal_damage_ignored_mob() {
    let inflict = || MapEvent::MobInflictStatus(on_mob(vec![certain(StatusEffect::Stun)]));
    let world = MobWorld::sturdy(1000);
    world.handle(inflict(), T);
    assert!(world.is_affected(StatusEffect::Stun));

    let world = MobWorld::sturdy(10);
    world.hit(10, Element::Neutral);
    world.handle(inflict(), T);
    assert!(!world.mob(|mob| mob.is_present()));
    assert!(!world.is_affected(StatusEffect::Stun));
}

#[test]
fn status_effect_source_invariant_inflict_after_lethal_damage_ignored_char() {
    let hit_then_inflict = |amount| {
        let world = World::with_character(idle_character());
        world
            .server
            .add_to_next_tick(GameEvent::CharacterDamage(damage(CHAR_ID, MOB_ID, amount, Element::Neutral)));
        world.inflict(vec![certain(StatusEffect::Stun)], T);
        world
    };
    assert!(hit_then_inflict(10).is_affected(StatusEffect::Stun));

    let world = hit_then_inflict(100);
    assert_eq!(world.hp(), 0);
    assert!(!world.is_affected(StatusEffect::Stun));
    world
        .server
        .add_to_next_tick(GameEvent::CharacterApplyStatusEffect(CharacterApplyStatusEffect {
            char_id: CHAR_ID,
            application: application(StatusEffect::Root, 60_000),
        }));
    world.game_tick(T + 40);
    assert!(!world.is_affected(StatusEffect::Root));
}

#[test]
fn status_effect_source_invariant_dot_before_expiry() {
    common::before_all();
    let world = World::with_character(idle_character());
    world.apply(poisoned(2000, 7), T);
    world.game_tick(T + 1000);
    assert_eq!(world.hp(), 93);
    world.game_tick(T + 2000);
    assert_eq!(world.hp(), 86);
    assert!(!world.is_affected(StatusEffect::Poisoned));
    world.game_tick(T + 3000);
    assert_eq!(world.hp(), 86);
}

fn burning(duration_ms: u32, magnitude: i32, source_id: u32) -> StatusEffectApplication {
    StatusEffectApplication {
        source_id,
        ..with_magnitude(StatusEffect::Burning, duration_ms, magnitude)
    }
}

fn killers(events: &[GameEvent]) -> Vec<u32> {
    events
        .iter()
        .filter_map(|event| match event {
            GameEvent::CharacterKillMonster(kill) => Some(kill.char_id),
            _ => None,
        })
        .collect()
}

#[test]
fn status_effect_source_invariant_mob_dot_kill_credit_once() {
    let world = MobWorld::sturdy(20);
    // The last of the three ticks falls on the expiry tick.
    world.apply(burning(3000, 8, CHAR_ID), T);

    for (step, hp, credited) in [(1, 12, 8), (2, 4, 16)] {
        world.iterate(T + step * 1000);
        world.mob(|mob| {
            assert_eq!((mob.hp(), mob.damages[&CHAR_ID]), (hp, credited));
            assert!(!mob.is_flinching());
            assert_eq!(mob.target_id, None);
        });
    }
    assert!(world.server_events().is_empty());

    world.iterate(T + 3000);
    world.iterate(T + 4000);

    assert!(world.map_instance.state().get_mob(MOB_ID).is_none());
    assert_eq!(killers(&world.server_events()), vec![CHAR_ID]);
    let vanished = world
        .map_events()
        .iter()
        .filter(|event| matches!(event, MapEvent::MobDeathClientNotification(location) if location.mob_id == MOB_ID))
        .count();
    assert_eq!(vanished, 1);
}

#[test]
fn status_effect_source_invariant_mob_dot_and_hit_die_once() {
    const POISONER: u32 = CHAR_ID + 1;
    // The tick kills first, the hit of the same iteration finds the mob dead.
    let world = MobWorld::sturdy(8);
    world.apply(burning(3000, 8, POISONER), T);
    world.iterate(T + 1000);
    world.hit(8, Element::Neutral);
    assert_eq!(killers(&world.server_events()), vec![POISONER]);

    // The hit kills first, a tick falls due before the mob is removed.
    let world = MobWorld::sturdy(8);
    world.apply(burning(3000, 8, POISONER), T);
    world.hit(8, Element::Neutral);
    world.iterate(T + 1000);
    assert_eq!(killers(&world.server_events()), vec![CHAR_ID]);
}

#[test]
fn status_effect_source_invariant_inflict_events_stress() {
    const MOBS: u32 = 100;
    const SENDERS: u32 = 4;
    const FIRST_MOB_ID: u32 = 400000;
    const EFFECTS: [StatusEffect; 2] = [StatusEffect::Stun, StatusEffect::Slow];
    common::before_all();
    let map: &'static Map = Box::leak(Box::new(Map::new(
        100,
        100,
        100 * 100,
        "z6_src".to_string(),
        "z6_src.gat".to_string(),
        Default::default(),
        Default::default(),
        Default::default(),
    )));
    let (sender, receiver) = create_mpsc::<Notification>();
    thread::spawn(move || receiver.iter().for_each(drop));
    let map_instance = Arc::new(MapInstance::from_map(
        test_script_vm(),
        map,
        0,
        vec![CellType::Walkable.as_flag(); 100 * 100 + 1],
        sender.clone(),
        MapItems::new(0),
        Arc::new(TasksQueue::new()),
    ));
    for index in 0..MOBS {
        let mut mob = aggressive_mob(10 + (index % 10) as u16 * 5, 10 + (index / 10) as u16 * 5);
        mob.id = FIRST_MOB_ID + index;
        map_instance.state_mut().insert_mob(mob);
    }
    let service = MapInstanceService::new(
        sender.clone(),
        GlobalConfigService::instance(),
        MobService::new(sender, GlobalConfigService::instance()),
        Arc::new(TasksQueue::new()),
    );
    MapInstanceLoop::start_map_instance_thread(map_instance.clone(), service);
    let running = RunningMapInstance(map_instance);

    // Two pairs of damage and inflict per mob, plus a Poison every other one.
    let producers: Vec<_> = (0..SENDERS)
        .map(|producer| {
            let map_instance = running.0.clone();
            thread::spawn(move || {
                for n in (producer..MOBS * 2).step_by(SENDERS as usize) {
                    let mob_id = FIRST_MOB_ID + n / 2;
                    let mut sources = vec![InflictSource {
                        duration: Some(600_000),
                        ..certain(EFFECTS[n as usize % 2])
                    }];
                    if n % 2 == 1 {
                        sources.push(InflictSource {
                            duration: Some(600_000),
                            ..certain(StatusEffect::Poisoned)
                        });
                    }
                    map_instance.add_to_next_tick(MapEvent::MobDamage(damage(mob_id, n, 0, Element::Neutral)));
                    map_instance.add_to_next_tick(MapEvent::MobInflictStatus(request(mob_id, n, sources)));
                    thread::sleep(Duration::from_millis(2));
                }
            })
        })
        .collect();
    producers.into_iter().for_each(|producer| producer.join().unwrap());

    let (report, reported) = sync_channel(1);
    running.0.add_to_next_tick(MapEvent::Inspect(MapInspection(Arc::new(move |state| {
        let effects: Vec<(u32, Vec<(StatusEffect, u32)>)> = (0..MOBS)
            .map(|index| {
                let mob = state.get_mob(FIRST_MOB_ID + index).unwrap();
                let active = [StatusEffect::Stun, StatusEffect::Slow, StatusEffect::Poisoned]
                    .into_iter()
                    .filter_map(|effect| mob.status_effects.get(effect).map(|active| (effect, active.source_id)))
                    .collect();
                (index, active)
            })
            .collect();
        report.send(effects).unwrap();
    }))));
    let effects = reported.recv_timeout(Duration::from_secs(5)).expect("map loop did not answer");
    assert_eq!(effects.len(), MOBS as usize);
    for (index, active) in effects {
        assert_eq!(
            active,
            vec![
                (StatusEffect::Stun, index * 2),
                (StatusEffect::Slow, index * 2 + 1),
                (StatusEffect::Poisoned, index * 2 + 1)
            ],
            "mob {index}"
        );
    }
}

// ---- beyond the matrix ----

#[test]
fn status_effect_source_late_loop_stops_ticking_at_death() {
    common::before_all();
    let mut character = idle_character();
    character.status.hp = 10;
    let world = World::with_character(character);
    world.apply(poisoned(5000, 7), T);
    world.sent();
    world.game_tick(T + 5000);
    assert_eq!(sent_hp(&world.sent()), vec![3, 0]);

    let mob = MobWorld::sturdy(8);
    mob.apply(burning(3000, 8, CHAR_ID), T);
    mob.iterate(T + 3000);
    assert_eq!(killers(&mob.server_events()), vec![CHAR_ID]);
}

/// The map events of one skill use on the mob, and the damage it carried.
fn use_skill_on_mob(skill: SkillEnum, weakened: bool) -> (u32, Vec<MapEvent>) {
    common::before_all();
    let mut character = brawler();
    let skill = skills::skill_enums::to_object(skill, 10).unwrap();
    character.set_skill_in_use(Some(MOB_ID), T, skill);
    let world = World::with_character(character);
    world.publish_mob(51, 50);
    if weakened {
        world.apply(weaken(), T);
    }
    world.character(|server, character| server.server_service().character_use_skill(server.state(), T + 100_000, character));
    let events = world.queued_map_events();
    let Some(MapEvent::MobDamage(hit)) = events.first() else {
        panic!("expected a damage first, got {events:?}");
    };
    (hit.damage, events.clone())
}

#[test]
fn status_effect_source_weaken_reduces_skill_damage() {
    let (healthy, _) = use_skill_on_mob(SkillEnum::TfPoison, false);
    assert!(healthy > 10, "{healthy}");
    let (weakened, _) = use_skill_on_mob(SkillEnum::TfPoison, true);
    assert_eq!(weakened, healthy * 80 / 100);
}

#[test]
fn status_effect_source_skill_without_status_on_hit_queues_none() {
    let (_, events) = use_skill_on_mob(SkillEnum::MgFirebolt, false);
    assert_eq!(events.len(), 1, "{events:?}");
}

#[test]
fn status_effect_source_inflict_unknown_mob_ignored() {
    let world = MobWorld::sturdy(1000);
    world.handle(
        MapEvent::MobInflictStatus(request(MOB_ID + 1, CHAR_ID, vec![certain(StatusEffect::Stun)])),
        T,
    );
    assert!(!world.is_affected(StatusEffect::Stun));
}

fn stacked_bonuses(character: &Character) -> Vec<BonusType> {
    let status_service = StatusService::new(GlobalConfigService::instance(), test_script_vm());
    snapshot_bonuses(&status_service.to_snapshot(&character.status))
}

#[test]
fn bonus_f32_status_resistance_stacks() {
    let cfg = cfg();
    let mut character = idle_character();
    passive(
        &mut character,
        BonusType::ResistanceToStatusPercentage(StatusEffect::Stun, 50.0),
    );
    character.status.temporary_bonuses.add(TemporaryStatusBonus::with_passive_skill(
        BonusType::ResistanceToStatusPercentage(StatusEffect::Stun, 50.0),
        0,
        2,
    ));
    let bonuses = stacked_bonuses(&character);
    let stun = source(StatusEffect::Stun, 20.0);
    let chance = request_chance(&cfg, &on_mob(vec![stun]), &stun, &target(&bonuses));
    assert!((chance - 10.0).abs() < 0.01, "{chance} != 10.0");
}

#[test]
fn bonus_f32_on_attack_chance_stacks() {
    let cfg = cfg();
    let mut character = idle_character();
    passive(
        &mut character,
        BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Stun, 3.0),
    );
    character.status.temporary_bonuses.add(TemporaryStatusBonus::with_passive_skill(
        BonusType::ChanceToInflictStatusOnAttackPercentage(StatusEffect::Stun, 2.0),
        0,
        2,
    ));
    let bonuses = stacked_bonuses(&character);
    let stun_sources: Vec<InflictSource> = basic_attack_sources(&cfg, Element::Neutral, &bonuses, 100)
        .into_iter()
        .filter(|s| s.effect == StatusEffect::Stun)
        .collect();
    assert_eq!(stun_sources.len(), 1, "{stun_sources:?}");
    assert!((stun_sources[0].rate - 5.0).abs() < 0.01, "{}", stun_sources[0].rate);
}
