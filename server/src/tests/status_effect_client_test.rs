use std::sync::Arc;
use std::sync::mpsc::{Receiver, sync_channel};

use models::enums::bonus::BonusType;
use models::enums::cell::CellType;
use models::enums::client_effect_icon::ClientEffectIcon;
use models::enums::element::Element;
use models::enums::mob::MobMode;
use models::enums::skill_enums::SkillEnum;
use models::enums::status::StatusEffect;
use models::enums::{EnumWithMaskValueU16, EnumWithMaskValueU32, EnumWithNumberValue};
use movement::position::Position;
use movement::{Movable, Movement};
use packets::packets::{
    PacketZcMsgStateChange, PacketZcMsgStateChangeNoTimer, PacketZcNotifyAct, PacketZcNotifyPlayerMove, PacketZcNotifyStandEntry,
    PacketZcNpcAckMapMove, PacketZcStateChange, PacketZcStopMove,
};

use crate::server::Server;
use crate::server::map_instance_loop::MapInstanceLoop;
use crate::server::model::action::Damage;
use crate::server::model::fov_grid::FovGrid;
use crate::server::model::events::client_notification::{AreaNotificationRangeType, Notification};
use crate::server::model::events::game_event::{CharacterChangeMap, CharacterMovement, GameEvent};
use crate::server::model::events::map_event::{MapEvent, MobApplyStatusEffect};
use crate::server::model::events::persistence_event::PersistenceEvent;
use crate::server::model::map_instance::MapInstance;
use crate::server::model::map_item::{MapItem, MapItemSnapshot, MapItemType, MapItems, ToMapItem};
use crate::server::model::status_effect::{ActiveStatusEffects, StatusEffectApplication};
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::map_instance_service::MapInstanceService;
use crate::server::service::mob_service::MobService;
use crate::server::service::status_effect_notification::{
    confused_destination, efst_of, efst_vals, knockback_destination, knockback_dir, knockback_immune, opt1_of, opt2_of,
};
use crate::server::state::mob::{Mob, MobAction};
use crate::tests::common;
use crate::tests::common::assert_helper::parse_packet;
use crate::tests::common::map_instance_helper::create_empty_map;
use crate::tests::common::mob_helper::create_mob_with_mode;
use crate::tests::common::test_script_vm;
use crate::tests::status_effect_test::{CHAR_ID, MOB_ID, T, World, application, cfg, idle_character, with_magnitude};

pub(crate) const OTHER_CHAR_ID: u32 = CHAR_ID + 1;
pub(crate) const SLOW: i16 = 13;
const ROOT: i16 = 45;
const BURNING: i16 = 737;
const NOMOTION: u8 = 4;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum To {
    Area(u16, u16),
    Char(u32),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Seen {
    State { aid: u32, opt1: i16, opt2: i16 },
    IconOn { aid: u32, index: i16, remain: u32, val: [i32; 3] },
    IconOff { aid: u32, index: i16 },
    Stop { aid: u32, x: i16, y: i16 },
    Act { gid: u32, target: u32, damage: i32, action: u8 },
    Stand { aid: u32, opt1: i16, opt2: i16 },
    Walk([u8; 6]),
    MapMove,
}

pub(crate) fn seen(notifications: &[Notification]) -> Vec<(To, Seen)> {
    let packetver = GlobalConfigService::instance().packetver();
    let mut out = vec![];
    for notification in notifications {
        let (to, bytes) = match notification {
            Notification::Area(area) => {
                let AreaNotificationRangeType::Fov { x, y, .. } = area.range_type else {
                    panic!("unexpected range {:?}", area.range_type);
                };
                (To::Area(x, y), area.serialized_packet())
            }
            Notification::Char(char) => (To::Char(char.char_id()), char.serialized_packet()),
        };
        for packet in parse_packet(bytes, packetver) {
            let packet = packet.as_any();
            let found = if let Some(p) = packet.downcast_ref::<PacketZcStateChange>() {
                assert_eq!((p.effect_state, p.is_pkmode_on), (0, false));
                Seen::State {
                    aid: p.aid,
                    opt1: p.body_state,
                    opt2: p.health_state,
                }
            } else if let Some(p) = packet.downcast_ref::<PacketZcMsgStateChange>() {
                assert!(p.state);
                Seen::IconOn {
                    aid: p.aid,
                    index: p.index,
                    remain: p.remain_ms,
                    val: p.val,
                }
            } else if let Some(p) = packet.downcast_ref::<PacketZcMsgStateChangeNoTimer>() {
                assert!(!p.state);
                Seen::IconOff {
                    aid: p.aid,
                    index: p.index,
                }
            } else if let Some(p) = packet.downcast_ref::<PacketZcStopMove>() {
                Seen::Stop {
                    aid: p.aid,
                    x: p.x_pos,
                    y: p.y_pos,
                }
            } else if let Some(p) = packet.downcast_ref::<PacketZcNotifyAct>() {
                Seen::Act {
                    gid: p.gid,
                    target: p.target_gid,
                    damage: p.damage,
                    action: p.action,
                }
            } else if let Some(p) = packet.downcast_ref::<PacketZcNotifyStandEntry>() {
                Seen::Stand {
                    aid: p.gid,
                    opt1: p.body_state,
                    opt2: p.health_state,
                }
            } else if let Some(p) = packet.downcast_ref::<PacketZcNotifyPlayerMove>() {
                Seen::Walk(p.move_data)
            } else if packet.downcast_ref::<PacketZcNpcAckMapMove>().is_some() {
                Seen::MapMove
            } else {
                continue;
            };
            out.push((to, found));
        }
    }
    out
}

pub(crate) fn status_packets(seen: &[(To, Seen)]) -> Vec<Seen> {
    seen.iter()
        .map(|(_, packet)| *packet)
        .filter(|packet| matches!(packet, Seen::State { .. } | Seen::IconOn { .. } | Seen::IconOff { .. }))
        .collect()
}

fn stops(seen: &[(To, Seen)]) -> Vec<(To, Seen)> {
    seen.iter()
        .filter(|(_, packet)| matches!(packet, Seen::Stop { .. }))
        .copied()
        .collect()
}

fn acts(seen: &[(To, Seen)]) -> Vec<(To, Seen)> {
    seen.iter()
        .filter(|(_, packet)| matches!(packet, Seen::Act { .. }))
        .copied()
        .collect()
}

fn state(aid: u32, opt1: i16, opt2: i16) -> Seen {
    Seen::State { aid, opt1, opt2 }
}

fn icon_on(aid: u32, index: i16, remain: u32, val0: i32) -> Seen {
    Seen::IconOn {
        aid,
        index,
        remain,
        val: [val0, 0, 0],
    }
}

pub(crate) fn icon_off(aid: u32, index: i16) -> Seen {
    Seen::IconOff { aid, index }
}

fn store_with(effects: &[StatusEffect]) -> ActiveStatusEffects {
    let mut store = ActiveStatusEffects::default();
    for effect in effects {
        store.apply(application(*effect, 60_000), &cfg(), T);
    }
    store
}

// ---- A: mapping and geometry ----

#[test]
fn status_view_opt1_freeze_beats_stun() {
    assert_eq!(opt1_of(&store_with(&[StatusEffect::Stun, StatusEffect::Freeze])), 2);
    assert_eq!(opt1_of(&store_with(&[StatusEffect::Freeze, StatusEffect::Stun])), 2);
    assert_eq!(opt1_of(&store_with(&[StatusEffect::Stun])), 3);
    assert_eq!(opt1_of(&store_with(&[StatusEffect::Poisoned, StatusEffect::Root])), 0);
}

#[test]
fn status_view_opt2_bits() {
    let all = store_with(&[StatusEffect::Poisoned, StatusEffect::Silence, StatusEffect::Confuse]);
    assert_eq!(opt2_of(&all), 0xD);
    assert_eq!(opt2_of(&store_with(&[StatusEffect::Silence])), 0x4);
    assert_eq!(opt2_of(&store_with(&[StatusEffect::Burning, StatusEffect::Stun])), 0);
}

#[test]
fn status_view_efst_mapping() {
    let index = |effect| efst_of(effect).map(|icon: ClientEffectIcon| icon.value());
    assert_eq!(index(StatusEffect::Slow), Some(13));
    assert_eq!(index(StatusEffect::Root), Some(45));
    assert_eq!(index(StatusEffect::Weaken), Some(418));
    assert_eq!(index(StatusEffect::Burning), Some(737));
    for effect in [
        StatusEffect::Stun,
        StatusEffect::Freeze,
        StatusEffect::Poisoned,
        StatusEffect::Silence,
        StatusEffect::Confuse,
    ] {
        assert_eq!(index(effect), None, "{effect:?}");
    }
}

#[test]
fn status_view_efst_vals_slow() {
    let mut store = ActiveStatusEffects::default();
    let slow = StatusEffectApplication {
        magnitude: -30,
        magnitude2: -10,
        ..application(StatusEffect::Slow, 3000)
    };
    store.apply(slow, &cfg(), T);
    assert_eq!(efst_vals(store.get(StatusEffect::Slow).unwrap()), [-30, -10, 0]);
}

#[test]
fn knockback_stops_before_wall() {
    let walkable = |x: u16, y: u16| (x, y) != (12, 10);
    assert_eq!(knockback_destination((10, 10), (1, 0), 3, 100, 100, walkable), (11, 10));
}

#[test]
fn knockback_clamps_to_map_edge() {
    assert_eq!(knockback_destination((97, 10), (1, 0), 5, 100, 100, |_, _| true), (99, 10));
    assert_eq!(knockback_destination((1, 1), (-1, -1), 5, 100, 100, |_, _| true), (0, 0));
    assert_eq!(knockback_destination((10, 98), (0, 1), 5, 100, 100, |_, _| true), (10, 99));
}

#[test]
fn knockback_blocked_returns_origin() {
    let walkable = |x: u16, y: u16| (x, y) != (11, 10);
    assert_eq!(knockback_destination((10, 10), (1, 0), 3, 100, 100, walkable), (10, 10));
}

#[test]
fn knockback_dir_signum() {
    assert_eq!(knockback_dir((3, 1), (5, 4)), Some((1, 1)));
    assert_eq!(knockback_dir((5, 4), (3, 4)), Some((-1, 0)));
    assert_eq!(knockback_dir((5, 4), (5, 4)), None);
}

#[test]
fn knockback_immune_boss_and_bonus() {
    assert!(knockback_immune(true, &[]));
    assert!(knockback_immune(false, &[BonusType::EnableNoKnockback]));
    assert!(!knockback_immune(false, &[]));
}

const DIRS: [(i32, i32); 8] = [(0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1), (1, 0), (1, 1)];

fn step(from: (u16, u16), dir: usize, cells: i32) -> (u16, u16) {
    let (dx, dy) = DIRS[dir % 8];
    ((from.0 as i32 + dx * cells) as u16, (from.1 as i32 + dy * cells) as u16)
}

fn seed_starting_at(dir: u8) -> u64 {
    (0..1000).find(|seed| fastrand::Rng::with_seed(*seed).u8(0..8) == dir).unwrap()
}

#[test]
fn confused_destination_seeded() {
    for start in 0..8u8 {
        let seed = seed_starting_at(start);
        let pick = |requested| {
            let mut rng = fastrand::Rng::with_seed(seed);
            confused_destination((50, 50), requested, &mut rng, 100, 100, |_, _| true)
        };
        assert_eq!(pick((53, 50)), Some(step((50, 50), start as usize, 3)));
        assert_eq!(pick((52, 54)), Some(step((50, 50), start as usize, 4)));
        assert_eq!(pick((59, 50)), Some(step((50, 50), start as usize, 5)));
        assert_eq!(pick((50, 50)), Some(step((50, 50), start as usize, 1)));
    }
}

#[test]
fn confused_destination_skips_walls() {
    let seed = seed_starting_at(7);
    let pick = |walkable: &dyn Fn(u16, u16) -> bool| {
        let mut rng = fastrand::Rng::with_seed(seed);
        confused_destination((50, 50), (52, 50), &mut rng, 100, 100, walkable)
    };
    let first = step((50, 50), 7, 2);
    let second = step((50, 50), 0, 2);
    assert_eq!(pick(&|x, y| (x, y) != first), Some(second));
    assert_eq!(pick(&|_, _| false), None);
    // Out of the map on every side but one.
    let mut rng = fastrand::Rng::with_seed(seed);
    assert_eq!(confused_destination((0, 0), (5, 0), &mut rng, 1, 6, |_, _| true), Some((0, 5)));
}

#[test]
fn clear_all_returns_removed() {
    let mut store = store_with(&[StatusEffect::Slow, StatusEffect::Stun]);
    assert_eq!(store.clear_all(), vec![StatusEffect::Slow, StatusEffect::Stun]);
    assert!(store.active().is_empty());
    assert_eq!(store.clear_all(), vec![]);
}

// ---- B: character notifications ----

pub(crate) fn character_world() -> World {
    World::with_character(idle_character())
}

pub(crate) fn sent(world: &World) -> Vec<(To, Seen)> {
    seen(&world.sent())
}

pub(crate) const AT_CHAR: To = To::Area(50, 50);

#[test]
fn char_stun_sends_state_change() {
    let world = character_world();
    world.apply(application(StatusEffect::Stun, 1500), T);
    let packets = sent(&world);
    assert!(packets.contains(&(AT_CHAR, state(CHAR_ID, 3, 0))), "{packets:?}");
    assert_eq!(status_packets(&packets), vec![state(CHAR_ID, 3, 0)]);
}

#[test]
fn char_slow_sends_efst_on() {
    let world = character_world();
    world.apply(with_magnitude(StatusEffect::Slow, 3000, -30), T);
    assert_eq!(sent(&world), vec![(AT_CHAR, icon_on(CHAR_ID, SLOW, 3000, -30))]);
}

#[test]
fn char_slow_expire_sends_efst_off() {
    let world = character_world();
    world.apply(with_magnitude(StatusEffect::Slow, 1500, -30), T);
    world.sent();
    world.game_tick(T + 1499);
    assert_eq!(status_packets(&sent(&world)), vec![]);
    world.game_tick(T + 1600);
    assert_eq!(sent(&world), vec![(AT_CHAR, icon_off(CHAR_ID, SLOW))]);
}

#[test]
fn char_slow_refresh_resends_efst() {
    let world = character_world();
    world.apply(with_magnitude(StatusEffect::Slow, 3000, -30), T);
    world.sent();
    world.apply(with_magnitude(StatusEffect::Slow, 4000, -40), T + 1000);
    assert_eq!(sent(&world), vec![(AT_CHAR, icon_on(CHAR_ID, SLOW, 4000, -40))]);
}

#[test]
fn rejected_inflict_sends_nothing() {
    let world = character_world();
    world.apply(application(StatusEffect::Root, 1500), T);
    assert_eq!(status_packets(&sent(&world)), vec![icon_on(CHAR_ID, ROOT, 1500, 0)]);
    world.game_tick(T + 1500);
    world.sent();
    world.apply(application(StatusEffect::Root, 1500), T + 1600);
    world.apply(application(StatusEffect::Slow, 0), T + 1600);
    assert_eq!(sent(&world), vec![]);
}

#[test]
fn char_death_clears_client_status() {
    let world = character_world();
    world.apply(with_magnitude(StatusEffect::Slow, 60_000, -30), T);
    world.apply(application(StatusEffect::Stun, 60_000), T);
    world.sent();
    world.character(|server, character| assert!(server.server_service().character_service().take_damage(character, 100)));
    let packets = sent(&world);
    assert!(packets.contains(&(AT_CHAR, icon_off(CHAR_ID, SLOW))), "{packets:?}");
    assert!(packets.contains(&(AT_CHAR, state(CHAR_ID, 0, 0))), "{packets:?}");
}

#[test]
fn char_freeze_break_sends_state_change() {
    let world = character_world();
    world.apply(application(StatusEffect::Freeze, 60_000), T);
    world.sent();
    world
        .server
        .add_to_next_tick(GameEvent::CharacterDamage(damage(CHAR_ID, 5, Element::Fire)));
    world.game_tick(T + 40);
    assert_eq!(status_packets(&sent(&world)), vec![state(CHAR_ID, 0, 0)]);
}

#[test]
fn opt2_recomputed_from_store() {
    let world = character_world();
    world.apply(with_magnitude(StatusEffect::Poisoned, 500, 1), T);
    assert_eq!(status_packets(&sent(&world)), vec![state(CHAR_ID, 0, 0x1)]);
    world.apply(application(StatusEffect::Silence, 2000), T + 10);
    assert_eq!(status_packets(&sent(&world)), vec![state(CHAR_ID, 0, 0x5)]);
    world.game_tick(T + 500);
    assert_eq!(status_packets(&sent(&world)), vec![state(CHAR_ID, 0, 0x4)]);
    world.game_tick(T + 2010);
    assert_eq!(status_packets(&sent(&world)), vec![state(CHAR_ID, 0, 0)]);
}

#[test]
fn apply_and_expire_same_tick_order() {
    let world = character_world();
    world.apply_event(with_magnitude(StatusEffect::Slow, 1, -30));
    world.apply_event(application(StatusEffect::Stun, 1));
    world.game_tick(T);
    world.game_tick(T + 40);
    let packets = status_packets(&sent(&world));
    let icons: Vec<Seen> = packets
        .iter()
        .filter(|packet| !matches!(packet, Seen::State { .. }))
        .copied()
        .collect();
    assert_eq!(icons, vec![icon_on(CHAR_ID, SLOW, 1, -30), icon_off(CHAR_ID, SLOW)]);
    let states: Vec<Seen> = packets
        .iter()
        .filter(|packet| matches!(packet, Seen::State { .. }))
        .copied()
        .collect();
    assert_eq!(states, vec![state(CHAR_ID, 3, 0), state(CHAR_ID, 0, 0)]);
    assert!(world.character(|_, character| character.status_effects.active().is_empty()));
}

#[test]
fn char_change_map_clears_icons_first() {
    let world = character_world();
    world.apply(application(StatusEffect::Root, 60_000), T);
    world.apply(application(StatusEffect::Stun, 60_000), T);
    world.sent();
    world.server.add_to_next_tick(GameEvent::CharacterChangeMap(CharacterChangeMap {
        char_id: CHAR_ID,
        new_map_name: "empty".to_string(),
        new_instance_id: 0,
        new_position: Some(Position { x: 10, y: 10, dir: 0 }),
    }));
    world.game_tick(T + 40);
    let packets = sent(&world);
    let position = |wanted: Seen| {
        packets
            .iter()
            .position(|(to, packet)| *to == To::Char(CHAR_ID) && *packet == wanted)
            .unwrap_or_else(|| panic!("{wanted:?} not sent to the character: {packets:?}"))
    };
    let map_move = position(Seen::MapMove);
    assert!(position(icon_off(CHAR_ID, ROOT)) < map_move, "{packets:?}");
    assert!(position(state(CHAR_ID, 0, 0)) < map_move, "{packets:?}");
    let to_area: Vec<_> = packets.iter().filter(|(to, _)| matches!(to, To::Area(..))).collect();
    assert!(to_area.is_empty(), "{to_area:?}");
}

// ---- mob harness ----

pub(crate) fn map_service(
    world_sender: std::sync::mpsc::SyncSender<Notification>,
) -> (
    MapInstanceService,
    Arc<crate::server::model::tasks_queue::TasksQueue<GameEvent>>,
) {
    let queue = Arc::new(Default::default());
    let service = MapInstanceService::new(
        world_sender.clone(),
        GlobalConfigService::instance(),
        MobService::new(world_sender, GlobalConfigService::instance()),
        Arc::clone(&queue),
    );
    (service, queue)
}

fn walkable_map(cells: Vec<u16>) -> MapInstance {
    let (sender, receiver) = sync_channel::<Notification>(64);
    // Only the service's channel is read.
    std::mem::forget(receiver);
    MapInstance::from_map(
        test_script_vm(),
        create_empty_map(),
        0,
        cells,
        sender,
        MapItems::new(0),
        Arc::new(Default::default()),
    )
}

pub(crate) struct MobScene {
    map_instance: MapInstance,
    service: MapInstanceService,
    notifications: Receiver<Notification>,
}

pub(crate) fn mob_at(x: u16, y: u16, mode: u32, hp: u32) -> Mob {
    common::before_all();
    let mut mob = create_mob_with_mode(MOB_ID, "PORING", mode);
    mob.x = x;
    mob.y = y;
    mob.set_hp(hp);
    mob
}

impl MobScene {
    pub(crate) fn new() -> Self {
        let mob = mob_at(50, 50, 0, 1000);
        let map_instance = walkable_map(vec![CellType::Walkable.as_flag(); 100 * 100 + 1]);
        map_instance.state_mut().insert_mob(mob);
        let (sender, notifications) = sync_channel::<Notification>(4096);
        let (service, _queue) = map_service(sender);
        Self {
            map_instance,
            service,
            notifications,
        }
    }

    fn handle(&self, event: MapEvent, tick: u128) {
        MapInstanceLoop::handle_event(&self.map_instance, &self.service, event, tick);
    }

    pub(crate) fn apply(&self, application: StatusEffectApplication, tick: u128) {
        self.handle(
            MapEvent::MobApplyStatusEffect(MobApplyStatusEffect {
                mob_id: MOB_ID,
                application,
            }),
            tick,
        );
    }

    fn mob<R>(&self, action: impl FnOnce(&mut Mob) -> R) -> R {
        action(self.map_instance.state_mut().mobs_mut().get_mut(&MOB_ID).unwrap())
    }

    pub(crate) fn iterate(&self, tick: u128) {
        MapInstanceLoop::mobs_iteration(&self.map_instance, &self.service, tick);
    }

    pub(crate) fn sent(&self) -> Vec<(To, Seen)> {
        seen(&self.notifications.try_iter().collect::<Vec<_>>())
    }
}

fn damage(target_id: u32, amount: u32, element: Element) -> Damage {
    Damage {
        target_id,
        attacker_id: if target_id == MOB_ID { CHAR_ID } else { MOB_ID },
        damage: amount,
        attacked_at: T + 100_000,
        damage_motion: 480,
        element,
    }
}

pub(crate) const AT_MOB: To = To::Area(50, 50);

#[test]
fn mob_freeze_break_sends_state_change() {
    let scene = MobScene::new();
    scene.apply(application(StatusEffect::Freeze, 60_000), T);
    assert_eq!(scene.sent(), vec![(AT_MOB, state(MOB_ID, 2, 0))]);
    scene.handle(MapEvent::MobDamage(damage(MOB_ID, 5, Element::Fire)), T + 20);
    assert_eq!(scene.sent(), vec![(AT_MOB, state(MOB_ID, 0, 0))]);
}

#[test]
fn mob_burning_efst_on_then_off() {
    let scene = MobScene::new();
    scene.apply(with_magnitude(StatusEffect::Burning, 500, 1), T);
    scene.iterate(T + 499);
    scene.iterate(T + 500);
    scene.iterate(T + 520);
    assert_eq!(
        status_packets(&scene.sent()),
        vec![icon_on(MOB_ID, BURNING, 500, 1), icon_off(MOB_ID, BURNING)]
    );
}

// ---- C: entering the field of view ----

pub(crate) fn load_fov(world: &World) -> Vec<(To, Seen)> {
    let view = world.map_instance.view();
    world.character(|server, character| {
        server
            .server_service()
            .character_service()
            .load_units_in_fov(
                server.state(),
                character,
                view.as_ref(),
                &FovGrid::of_instance(server.state(), &world.map_instance, view.as_ref()),
                T,
            )
    });
    sent(world)
}

pub(crate) fn publish(world: &World, mob: Mob) {
    world.map_instance.state_mut().insert_mob(mob);
    world.map_instance.publish_view();
}

#[test]
fn fov_mob_entry_carries_opt() {
    let world = character_world();
    let mut mob = mob_at(52, 50, 0, 50);
    mob.status_effects.apply(application(StatusEffect::Stun, 60_000), &cfg(), T);
    mob.status_effects
        .apply(with_magnitude(StatusEffect::Poisoned, 60_000, 1), &cfg(), T);
    publish(&world, mob);
    assert_eq!(
        load_fov(&world),
        vec![(
            To::Char(CHAR_ID),
            Seen::Stand {
                aid: MOB_ID,
                opt1: 3,
                opt2: 1
            }
        )]
    );
}

#[test]
fn fov_mob_entry_sends_active_efst() {
    let world = character_world();
    let mut mob = mob_at(52, 50, 0, 50);
    mob.status_effects
        .apply(with_magnitude(StatusEffect::Slow, 3000, -30), &cfg(), T - 1000);
    mob.status_effects.apply(application(StatusEffect::Root, 1000), &cfg(), T - 1000);
    publish(&world, mob);
    assert_eq!(
        load_fov(&world),
        vec![
            (
                To::Char(CHAR_ID),
                Seen::Stand {
                    aid: MOB_ID,
                    opt1: 0,
                    opt2: 0
                }
            ),
            (To::Char(CHAR_ID), icon_on(MOB_ID, SLOW, 2000, -30)),
        ]
    );
}

#[test]
fn fov_char_entry_sends_active_efst() {
    let world = character_world();
    let mut other = idle_character();
    other.char_id = OTHER_CHAR_ID;
    other.account_id += 1;
    other.x = 52;
    other.status_effects.apply(application(StatusEffect::Root, 5000), &cfg(), T);
    other.status_effects.apply(application(StatusEffect::Silence, 5000), &cfg(), T);
    let map_item = other.to_map_item();
    world.server.state_mut().insert_character(other);
    world.map_instance.state_mut().insert_item(map_item);
    world.map_instance.publish_view();
    assert_eq!(
        load_fov(&world),
        vec![
            (
                To::Char(CHAR_ID),
                Seen::Stand {
                    aid: OTHER_CHAR_ID,
                    opt1: 0,
                    opt2: 4
                }
            ),
            (To::Char(CHAR_ID), icon_on(OTHER_CHAR_ID, ROOT, 5000, 0)),
        ]
    );
}

// ---- D: movement lock, knockback, DoT numbers ----

#[test]
fn mob_lock_mid_step_sends_stop_move() {
    let standing = MobScene::new();
    standing.apply(application(StatusEffect::Root, 1500), T);
    assert_eq!(stops(&standing.sent()), vec![]);

    let walking = MobScene::new();
    walking.mob(|mob| {
        mob.movements = vec![Movement::new(52, 50, T + 500), Movement::new(51, 50, T + 500)];
        mob.action = MobAction::Moving;
    });
    walking.apply(application(StatusEffect::Root, 1500), T);
    assert_eq!(stops(&walking.sent()), vec![(AT_MOB, Seen::Stop { aid: MOB_ID, x: 50, y: 50 })]);
}

struct Hit {
    world: World,
    events: Vec<MapEvent>,
    packets: Vec<(To, Seen)>,
}

impl Hit {
    fn position(&self) -> (u16, u16) {
        let state = self.world.map_instance.state_mut();
        let mob = state.mobs().get(&MOB_ID).unwrap();
        (mob.x, mob.y)
    }

    fn knockbacks(&self) -> usize {
        knockbacks(&self.events)
    }
}

fn knockbacks(events: &[MapEvent]) -> usize {
    events.iter().filter(|event| matches!(event, MapEvent::MobKnockback(_))).count()
}

fn skilled_world(skill: SkillEnum, mob: Mob) -> World {
    common::before_all();
    let mut character = idle_character();
    character.status.str = 99;
    let skill = skills::skill_enums::to_object(skill, 1).unwrap();
    character.set_skill_in_use(Some(MOB_ID), T, skill);
    let world = World::with_character(character);
    publish(&world, mob);
    world
}

/// The skill goes through the game loop's service, then the map loop handles
/// what it queued.
fn hit_with(skill: SkillEnum, mob: Mob) -> Hit {
    let world = skilled_world(skill, mob);
    world.character(|server, character| server.server_service().character_use_skill(server.state(), T + 100_000, character));
    let events = world.queued_map_events();
    let (sender, notifications) = sync_channel::<Notification>(4096);
    let (service, _queue) = map_service(sender);
    for event in events.clone() {
        MapInstanceLoop::handle_event(&world.map_instance, &service, event, T + 100_000);
    }
    let packets = seen(&notifications.try_iter().collect::<Vec<_>>());
    Hit { world, events, packets }
}

fn normal_mob() -> Mob {
    mob_at(51, 50, 0, 100_000)
}

#[test]
fn skill_knockback_moves_mob() {
    let mut mob = normal_mob();
    mob.movements = vec![Movement::new(49, 50, T)];
    mob.action = MobAction::Moving;
    let hit = hit_with(SkillEnum::McCartrevolution, mob);
    assert!(
        matches!(
            &hit.events[..],
            [MapEvent::MobDamage(_), MapEvent::MobKnockback(knockback)]
                if knockback.mob_id == MOB_ID && knockback.attacker_id == CHAR_ID && knockback.dir == (1, 0) && knockback.cells == 2
        ),
        "{:?}",
        hit.events
    );
    assert_eq!(hit.position(), (53, 50));
    assert!(hit.world.map_instance.state_mut().mobs().get(&MOB_ID).unwrap().movements.is_empty());
    assert_eq!(
        stops(&hit.packets),
        vec![(To::Area(53, 50), Seen::Stop { aid: MOB_ID, x: 53, y: 50 })]
    );
}

#[test]
fn knockback_capped_by_config() {
    let hit = hit_with(SkillEnum::KnSpearstab, normal_mob());
    assert_eq!(hit.position(), (56, 50));
}

#[test]
fn boss_ignores_knockback() {
    let hit = hit_with(SkillEnum::McCartrevolution, mob_at(51, 50, MobMode::Boss.as_flag(), 100_000));
    assert_eq!(hit.knockbacks(), 1);
    assert_eq!(hit.position(), (51, 50));
    assert_eq!(stops(&hit.packets), vec![]);
}

#[test]
fn knockback_after_lethal_hit_skipped() {
    let hit = hit_with(SkillEnum::McCartrevolution, mob_at(51, 50, 0, 1));
    assert!(
        matches!(&hit.events[..], [MapEvent::MobDamage(_), MapEvent::MobKnockback(_)]),
        "{:?}",
        hit.events
    );
    assert_eq!(hit.position(), (51, 50));
    assert_eq!(stops(&hit.packets), vec![]);
}

#[test]
fn no_knockback_without_config_or_damage() {
    assert_eq!(hit_with(SkillEnum::SmBash, normal_mob()).knockbacks(), 0);

    let world = skilled_world(SkillEnum::McCartrevolution, normal_mob());
    let queued = |damage_to_target: i32| {
        world.character(|server, character| {
            let target = MapItemSnapshot::new(MapItem::new(MOB_ID, 1002, MapItemType::Mob), Position { x: 51, y: 50, dir: 0 });
            server
                .server_service()
                .queue_mob_knockback(&world.map_instance, character, target, damage_to_target)
        });
        knockbacks(&world.queued_map_events())
    };
    assert_eq!(queued(0), 0);
    assert_eq!(queued(10), 1);
}

#[test]
fn knockback_keeps_mob_target() {
    let mut mob = normal_mob();
    mob.target_id = Some(OTHER_CHAR_ID);
    let hit = hit_with(SkillEnum::McCartrevolution, mob);
    assert_eq!(hit.position(), (53, 50));
    let state = hit.world.map_instance.state_mut();
    let mob = state.mobs().get(&MOB_ID).unwrap();
    assert_eq!(mob.target_id, Some(OTHER_CHAR_ID));
    assert!(mob.is_flinching());
}

fn act(unit: u32, damage: i32) -> Seen {
    Seen::Act {
        gid: unit,
        target: unit,
        damage,
        action: NOMOTION,
    }
}

#[test]
fn mob_dot_tick_sends_damage_number() {
    let scene = MobScene::new();
    scene.apply(with_magnitude(StatusEffect::Poisoned, 5000, 25), T);
    scene.sent();
    scene.iterate(T + 1000);
    assert_eq!(acts(&scene.sent()), vec![(AT_MOB, act(MOB_ID, 25))]);

    let queue = scene.map_instance.task_queue();
    scene
        .service
        .mob_take_dot_damage(scene.map_instance.state_mut().as_mut(), MOB_ID, 0, CHAR_ID, &queue);
    assert_eq!(acts(&scene.sent()), vec![]);

    scene.mob(|mob| mob.set_hp(10));
    scene.iterate(T + 2000);
    assert_eq!(acts(&scene.sent()), vec![(AT_MOB, act(MOB_ID, 10))]);
}

#[test]
fn char_dot_tick_sends_damage_number() {
    let world = character_world();
    world.walk(T);
    world.apply(with_magnitude(StatusEffect::Poisoned, 5000, 25), T);
    world.sent();
    world.game_tick(T + 1000);
    let packets = sent(&world);
    assert_eq!(acts(&packets), vec![(AT_CHAR, act(CHAR_ID, 25))]);
    assert_eq!(stops(&packets), vec![]);
    assert_eq!(world.character(|_, character| character.movements().len()), 3);
}

// ---- E: confusion ----

fn walk_east(world: &World) -> Vec<(To, Seen)> {
    world.server.add_to_next_movement_tick(GameEvent::CharacterMove(CharacterMovement {
        char_id: CHAR_ID,
        start_at: T,
        destination: Position { x: 53, y: 50, dir: 0 },
        current_position: Position { x: 50, y: 50, dir: 0 },
        path: vec![Movement::new(53, 50, 0), Movement::new(52, 50, 0), Movement::new(51, 50, 0)],
        cancel_attack: false,
    }));
    let (notification_sender, notifications) = sync_channel::<Notification>(64);
    let (persistence_sender, _persistence_events) = sync_channel::<PersistenceEvent>(64);
    Server::character_movement_iteration(&world.server, T + 10, &notification_sender, &persistence_sender);
    seen(&notifications.try_iter().collect::<Vec<_>>())
}

fn route(world: &World) -> Vec<(u16, u16)> {
    world.character(|_, character| {
        character
            .movements()
            .iter()
            .rev()
            .map(|movement| (movement.position().x, movement.position().y))
            .collect()
    })
}

fn walk_packet(destination: (u16, u16)) -> (To, Seen) {
    let from = Position { x: 50, y: 50, dir: 0 };
    let to = Position {
        x: destination.0,
        y: destination.1,
        dir: 0,
    };
    (To::Char(CHAR_ID), Seen::Walk(from.to_move_data(&to)))
}

/// A world whose seed points north, away from the requested east.
fn north_seeded(confused: bool) -> World {
    let world = character_world();
    world.server.state_mut().status_rng = fastrand::Rng::with_seed(seed_starting_at(0));
    if confused {
        world.apply(application(StatusEffect::Confuse, 60_000), T);
    }
    world
}

#[test]
fn confused_character_walks_random_dir() {
    let world = north_seeded(true);
    let packets = walk_east(&world);
    assert_eq!(route(&world), vec![(50, 51), (50, 52), (50, 53)]);
    assert_eq!(packets, vec![walk_packet((50, 53))]);
}

#[test]
fn confused_character_blocked_drops_move() {
    let world = north_seeded(true);
    let mut cells = vec![0; 100 * 100 + 1];
    cells[50 + 50 * 100] = CellType::Walkable.as_flag();
    world
        .server
        .state_mut()
        .map_instances_mut()
        .insert("empty".to_string(), vec![Arc::new(walkable_map(cells))]);
    assert_eq!(walk_east(&world), vec![]);
    assert_eq!(route(&world), vec![]);
}

#[test]
fn unconfused_move_unchanged() {
    let confused = north_seeded(true);
    walk_east(&confused);
    assert_ne!(route(&confused).last(), Some(&(53, 50)));

    let world = north_seeded(false);
    assert_eq!(walk_east(&world), vec![walk_packet((53, 50))]);
    assert_eq!(route(&world), vec![(51, 50), (52, 50), (53, 50)]);
}
