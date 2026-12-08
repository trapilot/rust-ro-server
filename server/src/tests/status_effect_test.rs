use std::sync::Arc;
use std::sync::mpsc::{Receiver, sync_channel};
use std::time::Duration;
use std::{fs, thread};

use configuration::configuration::StatusEffectConfig;
use models::enums::cell::CellType;
use models::enums::element::Element;
use models::enums::mob::MobMode;
use models::enums::skill_enums::SkillEnum;
use models::enums::status::StatusEffect;
use models::enums::{EnumWithMaskValueU8, EnumWithMaskValueU16, EnumWithMaskValueU32, EnumWithNumberValue, EnumWithStringValue};
use movement::position::Position;
use movement::{Movable, Movement};
use packets::packets::{PacketZcDispel, PacketZcNotifySkill};
use packets::packets_parser::parse;
use rathena_script_lang_interpreter::lang::vm::{DebugFlag, Vm};
use tokio::runtime::Runtime;

use crate::server::Server;
use crate::server::map_instance_loop::MapInstanceLoop;
use crate::server::model::events::client_notification::Notification;
use crate::server::model::events::game_event::{
    CharacterApplyStatusEffect, CharacterAttack, CharacterChangeMap, CharacterMovement, CharacterUseSkill, GameEvent,
};
use crate::server::model::events::map_event::{MapEvent, MapInspection, MobApplyStatusEffect};
use crate::server::model::events::persistence_event::PersistenceEvent;
use crate::server::model::map::Map;
use crate::server::model::map_instance::{MapInstance, MapInstanceKey};
use crate::server::model::map_item::{MapItem, MapItemSnapshot, MapItemType, MapItems};
use crate::server::model::status_effect::{ActiveStatusEffects, ApplyOutcome, DispelKind, StatusEffectApplication, StatusLock, locks_of};
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::script::skill::ScriptSkillService;
use crate::server::service::battle_service::{BattleResultMode, BattleService};
use crate::server::service::character::character_service::CharacterService;
use crate::server::service::character::inventory_service::InventoryService;
use crate::server::service::character::skill_tree_service::SkillTreeService;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::item_service::ItemService;
use crate::server::service::map_instance_service::MapInstanceService;
use crate::server::service::mob_service::MobService;
use crate::server::service::script_service::ScriptService;
use crate::server::service::server_service::ServerService;
use crate::server::service::skill_service::SkillService;
use crate::server::service::status_effect_service::{
    InflictChanceInput, effect_duration, element_factor, inflict_chance, level_factor, roll_inflict,
};
use crate::server::service::status_service::StatusService;
use crate::server::state::character::Character;
use crate::server::state::mob::{Mob, MobAction};
use crate::tests::common;
use crate::tests::common::character_helper::create_character;
use crate::tests::common::map_instance_helper::create_empty_map_instance;
use crate::tests::common::mob_helper::create_mob_with_mode;
use crate::tests::common::mocked_repository::MockedRepository;
use crate::tests::common::{ServerBuilder, create_mpsc, test_script_vm};

pub(crate) const T: u128 = 1_000_000;
pub(crate) const CHAR_ID: u32 = 150000;
pub(crate) const MOB_ID: u32 = 300123;
const SKILL_LEVEL: u8 = 1;

pub(crate) fn cfg() -> StatusEffectConfig {
    serde_json::from_str(&fs::read_to_string("../config/status_effect.json").unwrap()).unwrap()
}

pub(crate) fn application(effect: StatusEffect, duration_ms: u32) -> StatusEffectApplication {
    StatusEffectApplication {
        effect,
        duration_ms,
        magnitude: 0,
        magnitude2: 0,
        source_id: 0,
        debuff_target: None,
    }
}

pub(crate) fn with_magnitude(effect: StatusEffect, duration_ms: u32, magnitude: i32) -> StatusEffectApplication {
    StatusEffectApplication {
        magnitude,
        ..application(effect, duration_ms)
    }
}

fn store_with(effects: &[StatusEffect]) -> ActiveStatusEffects {
    let mut store = ActiveStatusEffects::default();
    for effect in effects {
        assert_eq!(store.apply(application(*effect, 60_000), &cfg(), T), ApplyOutcome::Applied);
    }
    store
}

#[test]
fn status_effect_config_available_in_global_config() {
    common::before_all();
    assert_eq!(GlobalConfigService::instance().config().game.status_effect.effects.len(), 12);
}

#[test]
fn status_effect_enum_new_variants_keep_ids() {
    assert_eq!(StatusEffect::Poisoned.value(), 0);
    assert_eq!(StatusEffect::StripAll.value(), 22);
    assert_eq!(StatusEffect::Slow.value(), 23);
    assert_eq!(StatusEffect::Root.value(), 24);
    assert_eq!(StatusEffect::Weaken.value(), 25);
    assert_eq!(StatusEffect::from_string("Root"), StatusEffect::Root);
    assert_eq!(StatusEffect::Weaken.as_flag(), 1 << 25);
}

fn chance_input() -> InflictChanceInput {
    InflictChanceInput {
        effect: StatusEffect::Stun,
        source_rate: 20.0,
        attacker_rate_bonus_percent: 0.0,
        attacker_level: 10,
        target_level: 10,
        attack_element: Element::Neutral,
        target_element: Element::Neutral,
        element_resistance: 0.0,
        status_resistance: 0.0,
        resistance_reduction: 0.0,
        guaranteed: false,
        target_is_boss: false,
        target_is_immune: false,
    }
}

fn assert_close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.01, "expected {expected}, got {actual}");
}

#[test]
fn status_effect_chance_doc_example() {
    let input = InflictChanceInput {
        target_element: Element::Wind,
        element_resistance: 50.0,
        ..chance_input()
    };
    assert_close(inflict_chance(&cfg(), &input), 16.667);
}

#[test]
fn status_effect_chance_applies_rate_bonus_and_status_resistance() {
    let boosted = InflictChanceInput {
        attacker_rate_bonus_percent: 50.0,
        ..chance_input()
    };
    assert_close(inflict_chance(&cfg(), &boosted), 30.0);
    let resisted = InflictChanceInput {
        status_resistance: 100.0,
        ..chance_input()
    };
    assert_close(inflict_chance(&cfg(), &resisted), 10.0);
    let negative = InflictChanceInput {
        attacker_rate_bonus_percent: -200.0,
        ..chance_input()
    };
    assert_close(inflict_chance(&cfg(), &negative), 0.0);
}

#[test]
fn status_effect_chance_clamped_to_pmax_or_guaranteed() {
    let certain = InflictChanceInput {
        source_rate: 100.0,
        ..chance_input()
    };
    assert_close(inflict_chance(&cfg(), &certain), 75.0);
    let guaranteed = InflictChanceInput {
        guaranteed: true,
        ..certain
    };
    assert_close(inflict_chance(&cfg(), &guaranteed), 100.0);
    let overflowing = InflictChanceInput {
        source_rate: 500.0,
        ..guaranteed
    };
    assert_close(inflict_chance(&cfg(), &overflowing), 100.0);
}

#[test]
fn status_effect_level_factor_clamped() {
    assert_close(level_factor(&cfg(), 100, 1), 1.5);
    assert_close(level_factor(&cfg(), 1, 100), 0.5);
    assert_close(level_factor(&cfg(), 60, 50), 1.2);
    assert_close(level_factor(&cfg(), 50, 60), 0.8);
}

#[test]
fn status_effect_element_factor_cycle() {
    let cycle = [
        (Element::Neutral, Element::Wind),
        (Element::Wind, Element::Earth),
        (Element::Earth, Element::Water),
        (Element::Water, Element::Fire),
        (Element::Fire, Element::Neutral),
    ];
    for (strong, weak) in cycle {
        assert_close(element_factor(&cfg(), strong, weak), 1.25);
        assert_close(element_factor(&cfg(), weak, strong), 0.75);
    }
    assert_close(element_factor(&cfg(), Element::Fire, Element::Fire), 1.0);
    assert_close(element_factor(&cfg(), Element::Holy, Element::Wind), 1.0);
    assert_close(element_factor(&cfg(), Element::Neutral, Element::Ghost), 1.0);
}

#[test]
fn status_effect_chance_resistance_floor_zero() {
    let input = InflictChanceInput {
        element_resistance: 10.0,
        resistance_reduction: 40.0,
        ..chance_input()
    };
    assert_close(inflict_chance(&cfg(), &input), 20.0);
}

#[test]
fn status_effect_chance_boss_immune_only_control() {
    let boss_stun = InflictChanceInput {
        target_is_boss: true,
        ..chance_input()
    };
    assert_eq!(inflict_chance(&cfg(), &boss_stun), 0.0);
    let slow = InflictChanceInput {
        effect: StatusEffect::Slow,
        ..chance_input()
    };
    let boss_slow = InflictChanceInput {
        target_is_boss: true,
        ..slow
    };
    assert_close(inflict_chance(&cfg(), &boss_slow), inflict_chance(&cfg(), &slow));
    assert_close(inflict_chance(&cfg(), &boss_slow), 20.0);
}

#[test]
fn status_effect_chance_zero_cases() {
    let immune = InflictChanceInput {
        target_is_immune: true,
        guaranteed: true,
        ..chance_input()
    };
    assert_eq!(inflict_chance(&cfg(), &immune), 0.0);
    let no_rate = InflictChanceInput {
        source_rate: 0.0,
        ..chance_input()
    };
    assert_eq!(inflict_chance(&cfg(), &no_rate), 0.0);
    let unconfigured = InflictChanceInput {
        effect: StatusEffect::Curse,
        ..chance_input()
    };
    assert_eq!(inflict_chance(&cfg(), &unconfigured), 0.0);
}

#[test]
fn status_effect_roll_deterministic_bounds() {
    let mut rng = fastrand::Rng::with_seed(66);
    assert!((0..1000).all(|_| !roll_inflict(0.0, &mut rng)));
    assert!((0..1000).all(|_| roll_inflict(100.0, &mut rng)));
    let sequence = |seed| {
        let mut rng = fastrand::Rng::with_seed(seed);
        (0..1000).map(|_| roll_inflict(50.0, &mut rng)).collect::<Vec<bool>>()
    };
    assert_eq!(sequence(7), sequence(7));
    let hits = sequence(7).into_iter().filter(|hit| *hit).count();
    assert!((400..600).contains(&hits), "50% gave {hits}/1000");
}

#[test]
fn status_effect_duration_base_and_source() {
    let cfg = cfg();
    assert_eq!(effect_duration(&cfg, StatusEffect::Stun, None, 0.0, 0.0, false, false), 1500);
    assert_eq!(
        effect_duration(&cfg, StatusEffect::Stun, Some(2500), 0.0, 0.0, false, false),
        2500
    );
    assert_eq!(
        effect_duration(&cfg, StatusEffect::Curse, Some(2500), 0.0, 0.0, false, false),
        0
    );
}

#[test]
fn status_effect_duration_bonus_and_reduction() {
    let cfg = cfg();
    assert_eq!(
        effect_duration(&cfg, StatusEffect::Stun, None, 100.0, 100.0, false, false),
        1500
    );
    assert_eq!(effect_duration(&cfg, StatusEffect::Stun, None, 50.0, 0.0, false, false), 2250);
}

#[test]
fn status_effect_duration_pvp_and_boss() {
    let cfg = cfg();
    assert_eq!(effect_duration(&cfg, StatusEffect::Slow, None, 0.0, 0.0, true, false), 2100);
    assert_eq!(effect_duration(&cfg, StatusEffect::Slow, None, 0.0, 0.0, false, true), 1500);
    assert_eq!(effect_duration(&cfg, StatusEffect::Stun, None, 0.0, 0.0, false, true), 1500);
}

#[test]
fn status_effect_duration_clamp_and_negative_reduction() {
    let cfg = cfg();
    assert_eq!(effect_duration(&cfg, StatusEffect::Stun, None, 0.0, 1000.0, false, false), 500);
    assert_eq!(effect_duration(&cfg, StatusEffect::Stun, None, 500.0, 0.0, false, false), 3000);
    assert_eq!(effect_duration(&cfg, StatusEffect::Stun, None, 0.0, -50.0, false, false), 1500);
    assert_eq!(effect_duration(&cfg, StatusEffect::Stun, None, 0.0, -100.0, false, false), 1500);
}

#[test]
fn status_effect_store_apply_new() {
    let mut store = ActiveStatusEffects::default();
    let app = StatusEffectApplication {
        magnitude: 3,
        magnitude2: 4,
        source_id: 9,
        ..application(StatusEffect::Stun, 1500)
    };
    assert_eq!(store.apply(app, &cfg(), T), ApplyOutcome::Applied);
    assert!(store.is_active(StatusEffect::Stun));
    assert!(!store.is_active(StatusEffect::Root));
    let active = store.get(StatusEffect::Stun).unwrap();
    assert_eq!((active.started_at, active.expires_at), (T, T + 1500));
    assert_eq!((active.magnitude, active.magnitude2, active.source_id), (3, 4, 9));
    assert_eq!(active.next_tick_at, None);
    assert_eq!(
        store.locks(),
        StatusLock::NoMove.as_flag() | StatusLock::NoAttack.as_flag() | StatusLock::NoSkill.as_flag()
    );
    assert!(!store.can_move() && !store.can_attack() && !store.can_use_skill());
}

#[test]
fn status_effect_store_control_refresh_keeps_max() {
    for effect in [
        StatusEffect::Stun,
        StatusEffect::Freeze,
        StatusEffect::Root,
        StatusEffect::Silence,
        StatusEffect::Confuse,
    ] {
        let mut store = ActiveStatusEffects::default();
        store.apply(application(effect, 1000), &cfg(), T);
        assert_eq!(store.apply(application(effect, 500), &cfg(), T), ApplyOutcome::Refreshed);
        assert_eq!(store.get(effect).unwrap().expires_at, T + 1000, "{effect:?}");
        assert_eq!(store.apply(application(effect, 2000), &cfg(), T + 100), ApplyOutcome::Refreshed);
        assert_eq!(store.get(effect).unwrap().expires_at, T + 2100, "{effect:?}");
        assert_eq!(store.get(effect).unwrap().started_at, T, "{effect:?}");
    }
}

#[test]
fn status_effect_store_slow_keeps_strongest() {
    for effect in [StatusEffect::Slow, StatusEffect::Weaken] {
        let mut store = ActiveStatusEffects::default();
        store.apply(with_magnitude(effect, 3000, -20), &cfg(), T);
        assert_eq!(
            store.apply(with_magnitude(effect, 3000, -30), &cfg(), T + 100),
            ApplyOutcome::Refreshed
        );
        let active = store.get(effect).unwrap();
        assert_eq!((active.magnitude, active.expires_at), (-30, T + 3100), "{effect:?}");

        let weaker = with_magnitude(effect, 1000, -20);
        assert_eq!(store.apply(weaker, &cfg(), T + 200), ApplyOutcome::Refreshed);
        let active = store.get(effect).unwrap();
        assert_eq!((active.magnitude, active.expires_at), (-30, T + 1200), "{effect:?}");
    }
}

#[test]
fn status_effect_store_poison_refresh_keeps_tick() {
    for effect in [StatusEffect::Poisoned, StatusEffect::Burning] {
        let mut store = ActiveStatusEffects::default();
        store.apply(with_magnitude(effect, 5000, 5), &cfg(), T);
        assert_eq!(store.get(effect).unwrap().next_tick_at, Some(T + 1000));
        assert_eq!(
            store.apply(with_magnitude(effect, 5000, 8), &cfg(), T + 700),
            ApplyOutcome::Refreshed
        );
        let active = store.get(effect).unwrap();
        assert_eq!((active.magnitude, active.expires_at), (8, T + 5700), "{effect:?}");
        assert_eq!(active.next_tick_at, Some(T + 1000), "{effect:?}");

        store.apply(with_magnitude(effect, 2000, 3), &cfg(), T + 800);
        let active = store.get(effect).unwrap();
        assert_eq!((active.magnitude, active.expires_at), (8, T + 2800), "{effect:?}");
    }
}

#[test]
fn status_effect_store_expire_and_immunity_boundary() {
    let cfg = cfg();
    let mut store = ActiveStatusEffects::default();
    store.apply(application(StatusEffect::Stun, 1500), &cfg, T);
    assert!(store.expire(&cfg, T + 1499).is_empty());
    assert!(store.is_active(StatusEffect::Stun));
    assert_eq!(store.expire(&cfg, T + 1500), vec![StatusEffect::Stun]);
    assert!(!store.is_active(StatusEffect::Stun));
    assert!(store.can_move());
    let again = application(StatusEffect::Stun, 1500);
    assert_eq!(store.apply(again, &cfg, T + 1500 + 2999), ApplyOutcome::RejectedImmune);
    assert!(!store.is_active(StatusEffect::Stun));
    assert_eq!(store.apply(again, &cfg, T + 1500 + 3000), ApplyOutcome::Applied);
}

#[test]
fn status_effect_store_immunity_counts_from_expiry_even_when_processed_late() {
    let cfg = cfg();
    let mut store = ActiveStatusEffects::default();
    store.apply(application(StatusEffect::Stun, 1500), &cfg, T);
    store.expire(&cfg, T + 2000);
    let again = application(StatusEffect::Stun, 1500);
    assert_eq!(store.apply(again, &cfg, T + 4499), ApplyOutcome::RejectedImmune);
    store.expire(&cfg, T + 4500);
    assert_eq!(store.apply(again, &cfg, T + 4500), ApplyOutcome::Applied);
}

#[test]
fn status_effect_store_no_immunity_and_zero_duration() {
    let cfg = cfg();
    let mut store = ActiveStatusEffects::default();
    store.apply(application(StatusEffect::Slow, 1000), &cfg, T);
    assert_eq!(store.expire(&cfg, T + 1000), vec![StatusEffect::Slow]);
    assert_eq!(
        store.apply(application(StatusEffect::Slow, 1000), &cfg, T + 1000),
        ApplyOutcome::Applied
    );
    assert_eq!(
        store.apply(application(StatusEffect::Stun, 0), &cfg, T),
        ApplyOutcome::RejectedZeroDuration
    );
    assert!(!store.is_active(StatusEffect::Stun));
}

#[test]
fn status_effect_store_locks_union() {
    let cfg = cfg();
    let mut store = ActiveStatusEffects::default();
    store.apply(application(StatusEffect::Root, 1000), &cfg, T);
    store.apply(application(StatusEffect::Silence, 2000), &cfg, T);
    assert!(!store.can_move() && store.can_attack() && !store.can_use_skill());
    assert_eq!(store.expire(&cfg, T + 1000), vec![StatusEffect::Root]);
    assert!(store.can_move() && store.can_attack() && !store.can_use_skill());
}

#[test]
fn status_effect_store_remove_kind() {
    use StatusEffect::*;
    let cfg = cfg();
    let all = [Stun, Root, Silence, Confuse, Freeze, Slow, Weaken, Poisoned, Burning];
    let remaining = |store: &ActiveStatusEffects| all.into_iter().filter(|e| store.is_active(*e)).collect::<Vec<_>>();

    let mut store = store_with(&all);
    assert_eq!(
        store.remove_kind(DispelKind::Control, &cfg, T + 100),
        vec![Stun, Root, Silence, Confuse, Freeze]
    );
    assert_eq!(remaining(&store), vec![Slow, Weaken, Poisoned, Burning]);
    let stun = application(Stun, 1500);
    assert_eq!(store.apply(stun, &cfg, T + 100 + 2999), ApplyOutcome::RejectedImmune);
    assert_eq!(store.apply(stun, &cfg, T + 100 + 3000), ApplyOutcome::Applied);

    let mut store = store_with(&all);
    assert_eq!(store.remove_kind(DispelKind::Poison, &cfg, T), vec![Poisoned, Burning]);
    assert_eq!(remaining(&store), vec![Stun, Root, Silence, Confuse, Freeze, Slow, Weaken]);

    let mut store = store_with(&all);
    assert_eq!(store.remove_kind(DispelKind::Debuff, &cfg, T), vec![Slow, Weaken]);
    assert_eq!(remaining(&store), vec![Stun, Root, Silence, Confuse, Freeze, Poisoned, Burning]);
}

#[test]
fn status_effect_store_freeze_breaks_on_fire() {
    let cfg = cfg();
    let mut store = store_with(&[StatusEffect::Freeze, StatusEffect::Stun]);
    assert!(store.on_hit_by_element(Element::Water, &cfg, T + 10).is_empty());
    assert!(store.is_active(StatusEffect::Freeze));
    assert_eq!(store.on_hit_by_element(Element::Fire, &cfg, T + 10), vec![StatusEffect::Freeze]);
    assert!(!store.is_active(StatusEffect::Freeze));
    assert!(store.is_active(StatusEffect::Stun));
    let freeze = application(StatusEffect::Freeze, 2000);
    assert_eq!(store.apply(freeze, &cfg, T + 10 + 3999), ApplyOutcome::RejectedImmune);
    assert_eq!(store.apply(freeze, &cfg, T + 10 + 4000), ApplyOutcome::Applied);
}

#[test]
fn status_effect_store_clear_all() {
    let cfg = cfg();
    let mut store = ActiveStatusEffects::default();
    store.apply(application(StatusEffect::Stun, 100), &cfg, T);
    store.expire(&cfg, T + 100);
    store.apply(application(StatusEffect::Root, 5000), &cfg, T + 100);
    store.clear_all();
    assert!(!store.is_active(StatusEffect::Root));
    assert_eq!(store.locks(), 0);
    assert_eq!(
        store.apply(application(StatusEffect::Stun, 1500), &cfg, T + 101),
        ApplyOutcome::Applied
    );
}

#[test]
fn status_effect_locks_table() {
    let no_move = StatusLock::NoMove.as_flag();
    let no_attack = StatusLock::NoAttack.as_flag();
    let no_skill = StatusLock::NoSkill.as_flag();
    assert_eq!(no_move, 1);
    assert_eq!(locks_of(StatusEffect::Stun), no_move | no_attack | no_skill);
    assert_eq!(locks_of(StatusEffect::Freeze), no_move | no_attack | no_skill);
    assert_eq!(locks_of(StatusEffect::Root), no_move);
    assert_eq!(locks_of(StatusEffect::Silence), no_skill);
    assert_eq!(locks_of(StatusEffect::Confuse), no_attack);
    for effect in [
        StatusEffect::Slow,
        StatusEffect::Weaken,
        StatusEffect::Poisoned,
        StatusEffect::Burning,
        StatusEffect::Curse,
    ] {
        assert_eq!(locks_of(effect), 0, "{effect:?}");
    }
}

pub(crate) struct World {
    pub(crate) server: Server,
    pub(crate) map_instance: Arc<MapInstance>,
    /// Walks the services ask for, apart from the server's own movement queue.
    walk_requests: Arc<TasksQueue<GameEvent>>,
    notifications: Receiver<Notification>,
    persistence_events: Receiver<PersistenceEvent>,
}

fn world() -> World {
    common::before_all();
    // Buffered so the test thread can run the loop and read what it sent
    // afterwards.
    let (notification_sender, notifications) = sync_channel::<Notification>(4096);
    let (persistence_sender, persistence_events) = sync_channel::<PersistenceEvent>(256);
    let tasks_queue = Arc::new(TasksQueue::new());
    let configuration = GlobalConfigService::instance();
    StatusService::init(configuration, test_script_vm());
    let repository = Arc::new(MockedRepository);
    let battle_service = || {
        BattleService::new(
            notification_sender.clone(),
            StatusService::instance(),
            configuration,
            BattleResultMode::Normal,
        )
    };
    let skill_tree_service = || SkillTreeService::new(notification_sender.clone(), configuration);
    let walk_requests = Arc::new(TasksQueue::new());
    let server_service = ServerService::new(
        notification_sender.clone(),
        configuration,
        tasks_queue.clone(),
        walk_requests.clone(),
        test_script_vm(),
        InventoryService::new(
            notification_sender.clone(),
            persistence_sender.clone(),
            repository.clone(),
            configuration,
            tasks_queue.clone(),
        ),
        battle_service(),
        SkillService::new(
            notification_sender.clone(),
            persistence_sender.clone(),
            battle_service(),
            StatusService::instance(),
            configuration,
        ),
        StatusService::instance(),
        ScriptService::new(
            notification_sender.clone(),
            configuration,
            repository.clone(),
            tasks_queue.clone(),
            test_script_vm(),
        ),
        CharacterService::new(
            notification_sender.clone(),
            persistence_sender.clone(),
            repository.clone(),
            configuration,
            skill_tree_service(),
            StatusService::instance(),
            tasks_queue.clone(),
        ),
        skill_tree_service(),
        ItemService::new(
            notification_sender.clone(),
            persistence_sender.clone(),
            repository.clone(),
            test_script_vm(),
            configuration,
        ),
        ScriptSkillService::new(
            notification_sender.clone(),
            persistence_sender.clone(),
            repository.clone(),
            configuration,
        ),
    );
    let server = ServerBuilder::new(configuration.config(), server_service, Arc::new(Runtime::new().unwrap()))
        .tasks_queue(tasks_queue)
        .build();
    let map_instance = Arc::new(create_empty_map_instance(notification_sender, Arc::new(TasksQueue::new())));
    server
        .state_mut()
        .map_instances_mut()
        .insert("empty".to_string(), vec![map_instance.clone()]);
    World {
        server,
        map_instance,
        walk_requests,
        notifications,
        persistence_events,
    }
}

/// Not loaded from client side, so a game tick only runs expiry and queued
/// events.
pub(crate) fn idle_character() -> Character {
    let mut character = create_character();
    character.map_instance_key = MapInstanceKey::new("empty".to_string(), 0);
    character.loaded_from_client_side = false;
    character.x = 50;
    character.y = 50;
    // Max SP comes from the level: at level 1 no skill under test is affordable.
    character.status.base_level = 50;
    character.status.sp = 1000;
    character.status.max_sp = 1000;
    character.status.hp = 100;
    character.status.max_hp = 100;
    character
}

impl World {
    pub(crate) fn with_character(character: Character) -> World {
        let world = world();
        world.server.state_mut().insert_character(character);
        world
    }

    pub(crate) fn character<R>(&self, action: impl FnOnce(&Server, &mut Character) -> R) -> R {
        let mut state = self.server.state_mut();
        let character = state.characters_mut().get_mut(&CHAR_ID).unwrap();
        action(&self.server, character)
    }

    pub(crate) fn apply(&self, app: StatusEffectApplication, tick: u128) -> ApplyOutcome {
        self.character(|server, character| {
            server
                .server_service()
                .character_apply_status_effect(server.state(), character, app, tick)
        })
    }

    pub(crate) fn apply_event(&self, app: StatusEffectApplication) {
        self.server
            .add_to_next_tick(GameEvent::CharacterApplyStatusEffect(CharacterApplyStatusEffect {
                char_id: CHAR_ID,
                application: app,
            }));
    }

    pub(crate) fn game_tick(&self, tick: u128) {
        Server::game_loop_iteration(&self.server, tick);
    }

    pub(crate) fn movement_tick(&self, tick: u128) {
        let (notification_sender, _notifications) = sync_channel::<Notification>(64);
        let (persistence_sender, _persistence_events) = sync_channel::<PersistenceEvent>(64);
        Server::character_movement_iteration(&self.server, tick, &notification_sender, &persistence_sender);
    }

    pub(crate) fn walk(&self, tick: u128) {
        let (x, y) = self.character(|_, character| (character.x, character.y));
        self.server.add_to_next_movement_tick(GameEvent::CharacterMove(CharacterMovement {
            char_id: CHAR_ID,
            start_at: tick,
            destination: Position { x: x + 3, y, dir: 0 },
            current_position: Position { x, y, dir: 0 },
            path: vec![Movement::new(x + 3, y, 0), Movement::new(x + 2, y, 0), Movement::new(x + 1, y, 0)],
            cancel_attack: false,
        }));
        self.movement_tick(tick);
    }

    pub(crate) fn publish_mob(&self, x: u16, y: u16) {
        let mut mob = create_mob_with_mode(MOB_ID, "PORING", 0);
        mob.x = x;
        mob.y = y;
        self.map_instance.state_mut().insert_mob(mob);
        self.map_instance.publish_view();
    }

    pub(crate) fn persisted(&self) -> Vec<PersistenceEvent> {
        self.persistence_events.try_iter().collect()
    }

    pub(crate) fn sent(&self) -> Vec<Notification> {
        // The persistence channel is only drained so it can't fill up.
        self.persistence_events.try_iter().for_each(drop);
        self.notifications.try_iter().collect()
    }

    pub(crate) fn queued_map_events(&self) -> Vec<MapEvent> {
        let queue = self.map_instance.task_queue();
        std::iter::from_fn(|| queue.pop()).flatten().collect()
    }
}

pub(crate) fn dispelled_units(notifications: &[Notification]) -> Vec<u32> {
    let packetver = GlobalConfigService::instance().packetver();
    notifications
        .iter()
        .filter_map(|notification| match notification {
            Notification::Area(area) => parse(area.serialized_packet(), packetver)
                .as_any()
                .downcast_ref::<PacketZcDispel>()
                .map(|packet| packet.aid),
            Notification::Char(_) => None,
        })
        .collect()
}

fn sent_skill_damage(notifications: &[Notification]) -> bool {
    let packetver = GlobalConfigService::instance().packetver();
    notifications.iter().any(|notification| match notification {
        Notification::Area(area) => parse(area.serialized_packet(), packetver)
            .as_any()
            .downcast_ref::<PacketZcNotifySkill>()
            .is_some(),
        Notification::Char(_) => false,
    })
}

pub(crate) fn start_casting(character: &mut Character) {
    let skill = skills::skill_enums::to_object(SkillEnum::MgFirebolt, SKILL_LEVEL).unwrap();
    character.set_skill_in_use(Some(MOB_ID), T, skill);
}

fn casting_world() -> World {
    let mut character = idle_character();
    start_casting(&mut character);
    character.set_pending_skill(MOB_ID, SkillEnum::MgFirebolt.id(), SKILL_LEVEL);
    let world = World::with_character(character);
    world.publish_mob(52, 50);
    world
}

fn finish_cast(world: &World) -> (bool, bool) {
    for tick in [T + 100_000, T + 100_040, T + 100_080] {
        world.character(|server, character| server.server_service().character_use_skill(server.state(), tick, character));
    }
    let packet_sent = sent_skill_damage(&world.sent());
    let damage_queued = world
        .queued_map_events()
        .iter()
        .any(|event| matches!(event, MapEvent::MobDamage(_)));
    (packet_sent, damage_queued)
}

#[test]
fn status_effect_invariant_root_stops_and_blocks_movement() {
    // Given a character walking along a path
    let world = World::with_character(idle_character());
    world.walk(T);
    assert!(world.character(|_, character| character.is_moving()));
    // When Root is handled by the game loop
    world.apply_event(application(StatusEffect::Root, 60_000));
    world.game_tick(T + 1);
    // Then the path is gone
    assert!(world.character(|_, character| character.movements.is_empty()));
    let stopped_at = world.character(|_, character| (character.x, character.y));
    // And a later move request is dropped
    world.walk(T + 2);
    for step in 1..=10 {
        world.movement_tick(T + 2 + step * 200);
    }
    assert!(world.character(|_, character| character.movements.is_empty()));
    assert_eq!(world.character(|_, character| (character.x, character.y)), stopped_at);
    assert!(
        world.server.pop_movement_task().unwrap_or_default().is_empty(),
        "move was requeued"
    );
}

#[test]
fn status_effect_invariant_stun_interrupts_cast() {
    // Given a cast that does fire when left alone
    let control = casting_world();
    assert_eq!(finish_cast(&control), (true, true));
    let world = casting_world();
    // When Stun is handled during the cast
    world.apply_event(application(StatusEffect::Stun, 60_000));
    world.game_tick(T + 40);
    // Then the cast and the pending skill are gone and the area is told
    assert!(world.character(|_, character| character.skill_in_use.is_none()));
    assert!(world.character(|_, character| character.pending_skill.is_none()));
    assert!(!world.character(|_, character| character.is_using_skill()));
    assert_eq!(dispelled_units(&world.sent()), vec![CHAR_ID]);
    // And the skill never fires
    assert_eq!(finish_cast(&world), (false, false));
}

#[test]
fn status_effect_invariant_expire_before_events_same_tick() {
    // Given a Stun expiring on tick T and a new one handled on that same tick
    let mut character = idle_character();
    character.loaded_from_client_side = true;
    character
        .status_effects
        .apply(application(StatusEffect::Stun, 1500), &cfg(), T - 1500);
    let world = World::with_character(character);
    world.apply_event(application(StatusEffect::Stun, 1500));
    world.apply_event(application(StatusEffect::Silence, 1500));
    // When
    world.game_tick(T);
    // Then the events of the tick were handled
    assert!(world.character(|_, character| character.status_effects.is_active(StatusEffect::Silence)));
    // And expiry ran first, so the immunity it granted rejects the new one
    assert!(!world.character(|_, character| character.status_effects.is_active(StatusEffect::Stun)));
    assert!(world.character(|_, character| character.status_effects.can_move()));
}

#[test]
fn status_effect_silence_interrupts_root_does_not() {
    for effect in [StatusEffect::Silence, StatusEffect::Freeze] {
        let world = casting_world();
        assert_eq!(world.apply(application(effect, 2000), T + 10), ApplyOutcome::Applied);
        assert!(world.character(|_, character| character.skill_in_use.is_none()), "{effect:?}");
        assert!(world.character(|_, character| character.pending_skill.is_none()), "{effect:?}");
        assert_eq!(dispelled_units(&world.sent()), vec![CHAR_ID], "{effect:?}");
    }
    let world = casting_world();
    assert_eq!(
        world.apply(application(StatusEffect::Root, 2000), T + 10),
        ApplyOutcome::Applied
    );
    assert!(world.character(|_, character| character.skill_in_use.is_some()));
    assert!(world.character(|_, character| character.pending_skill.is_some()));
    assert!(dispelled_units(&world.sent()).is_empty());
}

#[test]
fn status_effect_silence_keeps_already_used_skill_delay() {
    let world = casting_world();
    world.character(|_, character| character.update_skill_used_at_tick(T + 5));
    world.apply(application(StatusEffect::Silence, 2000), T + 10);
    assert!(world.character(|_, character| character.skill_in_use.is_some()));
    assert!(world.character(|_, character| character.pending_skill.is_none()));
    assert!(dispelled_units(&world.sent()).is_empty());
}

#[test]
fn status_effect_rejected_application_has_no_side_effects() {
    let world = casting_world();
    world.character(|_, character| {
        character
            .status_effects
            .apply(application(StatusEffect::Stun, 100), &cfg(), T - 200);
        character.status_effects.expire(&cfg(), T);
        character.set_movement(vec![Movement::new(51, 50, T + 500)]);
    });
    let outcome = world.apply(application(StatusEffect::Stun, 1500), T + 10);
    assert_eq!(outcome, ApplyOutcome::RejectedImmune);
    assert!(world.character(|_, character| character.skill_in_use.is_some()));
    assert!(world.character(|_, character| character.pending_skill.is_some()));
    assert!(world.character(|_, character| character.is_moving()));
    assert!(world.sent().is_empty());
}

#[test]
fn status_effect_stun_blocks_attack() {
    let attack = GameEvent::CharacterAttack(CharacterAttack {
        char_id: CHAR_ID,
        target_id: MOB_ID,
        repeat: true,
    });
    for effect in [StatusEffect::Stun, StatusEffect::Confuse] {
        // Given a locked character
        let world = World::with_character(idle_character());
        world.apply(application(effect, 60_000), T);
        // When an attack request is handled
        world.server.add_to_next_tick(attack.clone());
        world.game_tick(T + 1);
        // Then
        assert!(world.character(|_, character| character.attack.is_none()), "{effect:?}");

        // Given an attack in progress
        let world = World::with_character(idle_character());
        world.character(|_, character| character.set_attack(MOB_ID, true, 0));
        // When
        world.apply(application(effect, 60_000), T);
        // Then
        assert!(world.character(|_, character| character.attack.is_none()), "{effect:?}");
        assert!(!world.character(|_, character| character.is_attacking()), "{effect:?}");
    }
    let world = World::with_character(idle_character());
    world.server.add_to_next_tick(attack);
    world.game_tick(T);
    assert!(world.character(|_, character| character.is_attacking()), "control");
}

#[test]
fn status_effect_locked_attack_is_cleared_before_chasing() {
    let world = World::with_character(idle_character());
    world.publish_mob(60, 50);
    world.character(|server, character| {
        character.status_effects.apply(application(StatusEffect::Stun, 60_000), &cfg(), T);
        character.set_attack(MOB_ID, true, 0);
        server.server_service().character_attack(server.state(), T + 1, character);
        assert!(character.attack.is_none());
        assert!(!character.is_attacking());
    });
    assert!(world.walk_requests.pop().is_none());
    assert!(world.sent().is_empty());
}

fn use_firebolt(world: &World, tick: u128) {
    world.character(|server, character| {
        let request = CharacterUseSkill {
            char_id: CHAR_ID,
            target_id: MOB_ID,
            skill_id: SkillEnum::MgFirebolt.id(),
            skill_level: SKILL_LEVEL,
        };
        server
            .server_service()
            .character_start_use_skill(server.state(), character, request, tick);
    });
}

#[test]
fn status_effect_silence_blocks_skill_root_allows_action() {
    let control = World::with_character(idle_character());
    control.publish_mob(52, 50);
    use_firebolt(&control, T + 1);
    assert!(control.character(|_, character| character.skill_in_use.is_some()), "control");

    // Given a silenced character in range of its target
    let world = World::with_character(idle_character());
    world.publish_mob(52, 50);
    world.apply(application(StatusEffect::Silence, 60_000), T);
    // When
    use_firebolt(&world, T + 1);
    // Then
    assert!(world.character(|_, character| character.skill_in_use.is_none()));
    assert!(world.character(|_, character| character.pending_skill.is_none()));

    // And a pending skill is dropped instead of cast
    world.character(|server, character| {
        character.set_pending_skill(MOB_ID, SkillEnum::MgFirebolt.id(), SKILL_LEVEL);
        server.server_service().character_pending_skill(server.state(), T + 2, character);
        assert!(character.pending_skill.is_none());
        assert!(character.skill_in_use.is_none());
    });

    // Given a rooted character
    let world = World::with_character(idle_character());
    world.publish_mob(52, 50);
    world.apply(application(StatusEffect::Root, 60_000), T);
    // Then it still casts and attacks
    use_firebolt(&world, T + 1);
    assert!(world.character(|_, character| character.skill_in_use.is_some()));
    world.character(|_, character| character.clear_skill_in_use());
    world.server.add_to_next_tick(GameEvent::CharacterAttack(CharacterAttack {
        char_id: CHAR_ID,
        target_id: MOB_ID,
        repeat: true,
    }));
    world.game_tick(T + 2);
    assert!(world.character(|_, character| character.is_attacking()));
}

#[test]
fn status_effect_expiry_in_game_loop() {
    let mut character = idle_character();
    character.loaded_from_client_side = true;
    let world = World::with_character(character);
    world.apply_event(application(StatusEffect::Stun, 1500));
    world.game_tick(T);

    world.game_tick(T + 1499);
    world.walk(T + 1499);
    assert!(!world.character(|_, character| character.is_moving()));
    assert!(world.character(|_, character| character.status_effects.is_active(StatusEffect::Stun)));

    world.game_tick(T + 1500);
    world.walk(T + 1500);
    assert!(world.character(|_, character| character.is_moving()));
    assert!(!world.character(|_, character| character.status_effects.is_active(StatusEffect::Stun)));
}

#[test]
fn status_effect_expires_for_character_not_yet_loaded() {
    let world = World::with_character(idle_character());
    world.apply_event(application(StatusEffect::Root, 1000));
    world.game_tick(T);
    assert!(world.character(|_, character| character.status_effects.is_active(StatusEffect::Root)));
    world.game_tick(T + 1000);
    assert!(!world.character(|_, character| character.status_effects.is_active(StatusEffect::Root)));
}

#[test]
fn status_effect_locked_character_does_not_step() {
    let world = World::with_character(idle_character());
    world.walk(T);
    world.character(|_, character| {
        character.status_effects.apply(application(StatusEffect::Root, 60_000), &cfg(), T);
    });
    for step in 1..=5 {
        world.movement_tick(T + step * 500);
    }
    assert_eq!(world.character(|_, character| (character.x, character.y)), (50, 50));
    assert_eq!(world.character(|_, character| character.movements.len()), 3);
}

#[test]
fn status_effect_root_leaves_walking_character_idle() {
    let world = World::with_character(idle_character());
    world.walk(T);
    world.apply(application(StatusEffect::Root, 60_000), T + 1);
    assert!(world.character(|_, character| character.is_idle()));
}

#[test]
fn status_effect_cleared_on_map_change_and_death() {
    // Given
    let world = World::with_character(idle_character());
    world.apply(application(StatusEffect::Stun, 60_000), T);
    // When
    world.server.add_to_next_tick(GameEvent::CharacterChangeMap(CharacterChangeMap {
        char_id: CHAR_ID,
        new_map_name: "empty".to_string(),
        new_instance_id: 0,
        new_position: Some(Position { x: 10, y: 10, dir: 0 }),
    }));
    world.game_tick(T + 1);
    // Then
    assert!(!world.character(|_, character| character.status_effects.is_active(StatusEffect::Stun)));

    world.character(|server, character| {
        character.status_effects.apply(application(StatusEffect::Stun, 60_000), &cfg(), T);
        assert!(!server.server_service().character_service().take_damage(character, 40));
        assert!(character.status_effects.is_active(StatusEffect::Stun));
        assert!(server.server_service().character_service().take_damage(character, 60));
        assert!(!character.status_effects.is_active(StatusEffect::Stun));
        assert!(character.status_effects.can_move());
    });
}

#[test]
fn status_effect_apply_unknown_character_ignored() {
    let world = World::with_character(idle_character());
    world
        .server
        .add_to_next_tick(GameEvent::CharacterApplyStatusEffect(CharacterApplyStatusEffect {
            char_id: CHAR_ID + 1,
            application: application(StatusEffect::Stun, 1500),
        }));
    world.apply_event(application(StatusEffect::Root, 1500));
    world.game_tick(T);
    assert!(!world.character(|_, character| character.status_effects.is_active(StatusEffect::Stun)));
    assert!(world.character(|_, character| character.status_effects.is_active(StatusEffect::Root)));
}

pub(crate) fn aggressive_mob(x: u16, y: u16) -> Mob {
    common::before_all();
    let mode = MobMode::CanMove.as_flag() | MobMode::Aggressive.as_flag() | MobMode::CanAttack.as_flag();
    let mut mob = create_mob_with_mode(MOB_ID, "PORING", mode);
    mob.x = x;
    mob.y = y;
    mob
}

pub(crate) struct MobWorld {
    pub(crate) map_instance: MapInstance,
    pub(crate) service: MapInstanceService,
    pub(crate) server_task_queue: Arc<TasksQueue<GameEvent>>,
}

impl MobWorld {
    pub(crate) fn new(mob: Mob, character_at: Option<(u16, u16)>) -> Self {
        common::before_all();
        let (sender, receiver) = create_mpsc::<Notification>();
        thread::spawn(move || receiver.iter().for_each(drop));
        let map_instance = create_empty_map_instance(sender.clone(), Arc::new(TasksQueue::new()));
        let server_task_queue = Arc::new(TasksQueue::new());
        let service = MapInstanceService::new(
            sender.clone(),
            GlobalConfigService::instance(),
            MobService::new(sender, GlobalConfigService::instance()),
            server_task_queue.clone(),
        );
        map_instance.state_mut().insert_mob(mob);
        let characters = character_at
            .map(|(x, y)| MapItemSnapshot::new(MapItem::new(CHAR_ID, 0, MapItemType::Character), Position { x, y, dir: 0 }))
            .into_iter()
            .collect();
        service.update_mobs_fov(map_instance.state_mut().as_mut(), characters);
        Self {
            map_instance,
            service,
            server_task_queue,
        }
    }

    pub(crate) fn mob<R>(&self, action: impl FnOnce(&mut Mob) -> R) -> R {
        action(self.map_instance.state_mut().mobs_mut().get_mut(&MOB_ID).unwrap())
    }

    pub(crate) fn handle(&self, event: MapEvent, tick: u128) {
        MapInstanceLoop::handle_event(&self.map_instance, &self.service, event, tick);
    }

    pub(crate) fn apply(&self, app: StatusEffectApplication, tick: u128) {
        self.handle(
            MapEvent::MobApplyStatusEffect(MobApplyStatusEffect {
                mob_id: MOB_ID,
                application: app,
            }),
            tick,
        );
    }

    pub(crate) fn act(&self, tick: u128) {
        let queue = self.map_instance.task_queue();
        self.service.mobs_action(self.map_instance.state_mut().as_mut(), queue, tick);
    }

    pub(crate) fn attacks_after_acting(&self, tick: u128) -> usize {
        self.act(tick);
        let queue = self.map_instance.task_queue();
        std::iter::from_fn(|| queue.pop())
            .flatten()
            .filter(|event| matches!(event, MapEvent::MobAttackCharacter(_)))
            .count()
    }

    pub(crate) fn start_walking(&self, move_at: u128) {
        self.mob(|mob| {
            mob.movements = vec![Movement::new(48, 50, move_at), Movement::new(49, 50, move_at)];
            mob.action = MobAction::Moving;
        });
    }

    pub(crate) fn position(&self) -> (u16, u16) {
        self.mob(|mob| (mob.x, mob.y))
    }
}

#[test]
fn status_effect_invariant_mob_stun_via_map_event() {
    // Given an aggressive mob next to a character, which attacks when left alone
    let control = MobWorld::new(aggressive_mob(50, 50), Some((51, 50)));
    assert_eq!(control.attacks_after_acting(T), 1);
    let world = MobWorld::new(aggressive_mob(50, 50), Some((51, 50)));
    // When Stun is queued
    world
        .map_instance
        .add_to_next_tick(MapEvent::MobApplyStatusEffect(MobApplyStatusEffect {
            mob_id: MOB_ID,
            application: application(StatusEffect::Stun, 60_000),
        }));
    // Then queueing alone changes nothing
    assert!(!world.mob(|mob| mob.status_effects.is_active(StatusEffect::Stun)));
    // When the owning loop handles it
    for event in world.map_instance.task_queue().pop().unwrap() {
        world.handle(event, T);
    }
    // Then
    assert!(world.mob(|mob| mob.status_effects.is_active(StatusEffect::Stun)));
    world.start_walking(T);
    world.service.mobs_movement(world.map_instance.state_mut().as_mut(), T + 1);
    assert_eq!(world.position(), (50, 50));
    world.mob(|mob| {
        mob.movements.clear();
        mob.action = MobAction::Idle;
    });
    for step in 0..20 {
        assert_eq!(world.attacks_after_acting(T + 10_000 + step * 5_000), 0);
    }
    assert!(world.mob(|mob| mob.movements.is_empty()));
}

#[test]
fn status_effect_mob_stun_stops_walk_and_attack() {
    let world = MobWorld::new(aggressive_mob(50, 50), Some((51, 50)));
    assert_eq!(world.attacks_after_acting(T), 1);
    world.mob(|mob| mob.target_id = Some(CHAR_ID));
    world.apply(application(StatusEffect::Stun, 60_000), T + 1);
    assert!(world.mob(|mob| mob.is_idle()));
    assert_eq!(world.mob(|mob| mob.target_id), Some(CHAR_ID));

    let walking = MobWorld::new(aggressive_mob(50, 50), None);
    walking.start_walking(T + 500);
    walking.apply(application(StatusEffect::Stun, 60_000), T);
    assert!(walking.mob(|mob| mob.movements.is_empty() && mob.is_idle()));
}

#[test]
fn status_effect_mob_confuse_drops_attack_keeps_target() {
    let world = MobWorld::new(aggressive_mob(50, 50), Some((51, 50)));
    assert_eq!(world.attacks_after_acting(T), 1);
    world.mob(|mob| mob.target_id = Some(CHAR_ID));
    world.apply(application(StatusEffect::Confuse, 2000), T + 1);
    assert!(world.mob(|mob| mob.is_idle()));
    assert_eq!(world.mob(|mob| mob.target_id), Some(CHAR_ID));
    for step in 0..10 {
        assert_eq!(world.attacks_after_acting(T + 10_000 + step * 5_000), 0);
        assert!(!world.mob(|mob| mob.is_attacking() || mob.is_chasing()));
    }
    world.mob(|mob| {
        mob.status_effects.expire(&cfg(), T + 100_000);
        mob.movements.clear();
        mob.action = MobAction::Idle;
        mob.x = 50;
        mob.y = 50;
    });
    assert_eq!(world.attacks_after_acting(T + 100_000), 1);
}

#[test]
fn status_effect_mob_root_can_attack() {
    // Given a rooted mob with an adjacent target
    let world = MobWorld::new(aggressive_mob(50, 50), Some((51, 50)));
    world.apply(application(StatusEffect::Root, 60_000), T);
    assert_eq!(world.attacks_after_acting(T + 1), 1);

    // Given a target out of attack range, which an unrooted mob chases
    let control = MobWorld::new(aggressive_mob(50, 50), Some((55, 50)));
    control.act(T);
    assert!(control.mob(|mob| !mob.movements.is_empty()));
    let world = MobWorld::new(aggressive_mob(50, 50), Some((55, 50)));
    world.apply(application(StatusEffect::Root, 60_000), T);
    for step in 0..20 {
        world.act(T + 1 + step * 5_000);
        assert!(world.mob(|mob| mob.movements.is_empty()), "chased at step {step}");
    }
    assert_eq!(world.position(), (50, 50));

    // Given no target at all, it does not wander either
    let world = MobWorld::new(aggressive_mob(50, 50), None);
    world.apply(application(StatusEffect::Root, 60_000), T);
    for step in 0..40 {
        world.act(T + 1 + step * 5_000);
        assert!(world.mob(|mob| mob.movements.is_empty()), "wandered at step {step}");
    }
}

#[test]
fn status_effect_mob_expiry_in_map_loop() {
    let world = MobWorld::new(aggressive_mob(50, 50), None);
    world.apply(application(StatusEffect::Stun, 1500), T);
    world.start_walking(T);
    MapInstanceLoop::mobs_iteration(&world.map_instance, &world.service, T + 1499);
    assert_eq!(world.position(), (50, 50));
    assert!(world.mob(|mob| mob.status_effects.is_active(StatusEffect::Stun)));
    MapInstanceLoop::mobs_iteration(&world.map_instance, &world.service, T + 1500);
    assert_eq!(world.position(), (49, 50));
    assert!(!world.mob(|mob| mob.status_effects.is_active(StatusEffect::Stun)));
}

#[test]
fn status_effect_apply_unknown_mob_ignored() {
    let world = MobWorld::new(aggressive_mob(50, 50), None);
    world.handle(
        MapEvent::MobApplyStatusEffect(MobApplyStatusEffect {
            mob_id: MOB_ID + 1,
            application: application(StatusEffect::Stun, 1500),
        }),
        T,
    );
    assert!(!world.mob(|mob| mob.status_effects.is_active(StatusEffect::Stun)));
}

/// Shuts the map thread down on drop, so a failed assertion does not leak it.
pub(crate) struct RunningMapInstance(pub(crate) Arc<MapInstance>);

impl Drop for RunningMapInstance {
    fn drop(&mut self) {
        self.0.shutdown();
    }
}

#[test]
fn status_effect_invariant_mob_events_stress() {
    const MOBS: u32 = 100;
    const SENDERS: u32 = 4;
    const FIRST_MOB_ID: u32 = 400000;
    // Given a running map instance thread
    common::before_all();
    let map: &'static Map = Box::leak(Box::new(Map::new(
        100,
        100,
        100 * 100,
        "z6_st".to_string(),
        "z6_st.gat".to_string(),
        Default::default(),
        Default::default(),
        Default::default(),
    )));
    let (sender, receiver) = create_mpsc::<Notification>();
    thread::spawn(move || receiver.iter().for_each(drop));
    let map_instance = Arc::new(MapInstance::from_map(
        Arc::new(Vm::new("../native_functions_list.txt", DebugFlag::None.value())),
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

    // When other threads send one Stun and one Root per mob while the loop runs
    let producers: Vec<_> = (0..SENDERS)
        .map(|producer| {
            let map_instance = running.0.clone();
            thread::spawn(move || {
                for n in (producer..MOBS * 2).step_by(SENDERS as usize) {
                    let effect = if n % 2 == 0 { StatusEffect::Stun } else { StatusEffect::Root };
                    map_instance.add_to_next_tick(MapEvent::MobApplyStatusEffect(MobApplyStatusEffect {
                        mob_id: FIRST_MOB_ID + n / 2,
                        application: StatusEffectApplication {
                            source_id: n,
                            ..application(effect, 600_000)
                        },
                    }));
                    thread::sleep(Duration::from_millis(2));
                }
            })
        })
        .collect();
    producers.into_iter().for_each(|producer| producer.join().unwrap());

    // Then, queued after all of them, the loop reports every effect it was sent
    let (report, reported) = sync_channel(1);
    running.0.add_to_next_tick(MapEvent::Inspect(MapInspection(Arc::new(move |state| {
        let effects: Vec<(u32, Vec<(StatusEffect, u32)>)> = (0..MOBS)
            .map(|index| {
                let mob = state.get_mob(FIRST_MOB_ID + index).unwrap();
                let active = [StatusEffect::Stun, StatusEffect::Root, StatusEffect::Silence]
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
            vec![(StatusEffect::Stun, index * 2), (StatusEffect::Root, index * 2 + 1)],
            "mob {index}"
        );
    }
}
