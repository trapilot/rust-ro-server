use configuration::configuration::MoveModeWuxiaConfig;
use models::enums::EnumWithNumberValue;
use models::enums::status::{StatusEffect, StatusTypes};
use movement::position::Position;
use movement::{Movable, Movement};
use packets::packets::{
    PacketCzJxMount, PacketCzJxPkMode, PacketZcJxMoveMode, PacketZcJxStamina, PacketZcNotifyStandEntry, PacketZcNotifyStandEntryNoHp,
    PacketZcParChange, PacketZcStateChange,
};
use packets::packets_parser::parse;

use crate::server::model::events::client_notification::Notification;
use crate::server::model::events::game_event::{CharacterSetMount, CharacterSetPkMode, GameEvent};
use crate::server::model::map_instance::MapInstanceKey;
use crate::server::model::map_item::ToMapItem;
use crate::server::model::move_mode::{MoveMode, StepOutcome};
use crate::server::request_handler::movement::{jx_mount_event, jx_pk_mode_event};
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::state::character::Character;
use crate::tests::common::assert_helper::parse_packet;
use crate::tests::common::character_helper::add_item_in_inventory;
use crate::tests::common::{NO_MOUNT_MAP, move_mode_config};
use crate::tests::status_effect_client_test::{AT_CHAR, OTHER_CHAR_ID, To};
use crate::tests::status_effect_test::{CHAR_ID, T, World, application, cfg as status_cfg, idle_character, with_magnitude};

const RIDING: i32 = 0x20;
const TO_SELF: To = To::Char(CHAR_ID);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Jx {
    State {
        aid: u32,
        effect_state: i32,
        pk: bool,
    },
    Stamina {
        stamina: u16,
        max: u16,
    },
    Mode {
        aid: u32,
        pk: u8,
        mounted: u8,
        walking: u8,
        speed: i16,
    },
    Stand {
        gid: u32,
        effect_state: i32,
        pk: bool,
        speed: i16,
    },
    NewEntry {
        gid: u32,
        effect_state: i32,
        pk: bool,
        speed: i16,
    },
    ParSpeed(i32),
}

fn collect(notifications: &[Notification]) -> Vec<(To, Jx)> {
    let packetver = GlobalConfigService::instance().packetver();
    let mut out = vec![];
    for notification in notifications {
        let (to, bytes) = match notification {
            Notification::Area(area) => {
                let crate::server::model::events::client_notification::AreaNotificationRangeType::Fov { x, y, .. } = area.range_type else {
                    panic!("unexpected range {:?}", area.range_type);
                };
                (To::Area(x, y), area.serialized_packet())
            }
            Notification::Char(char) => (To::Char(char.char_id()), char.serialized_packet()),
        };
        for packet in parse_packet(bytes, packetver) {
            let packet = packet.as_any();
            let found = if let Some(p) = packet.downcast_ref::<PacketZcStateChange>() {
                Jx::State {
                    aid: p.aid,
                    effect_state: p.effect_state,
                    pk: p.is_pkmode_on,
                }
            } else if let Some(p) = packet.downcast_ref::<PacketZcJxStamina>() {
                Jx::Stamina {
                    stamina: p.stamina,
                    max: p.max_stamina,
                }
            } else if let Some(p) = packet.downcast_ref::<PacketZcJxMoveMode>() {
                Jx::Mode {
                    aid: p.aid,
                    pk: p.pk_mode,
                    mounted: p.mounted,
                    walking: p.walking,
                    speed: p.speed_percent,
                }
            } else if let Some(p) = packet.downcast_ref::<PacketZcNotifyStandEntry>() {
                Jx::Stand {
                    gid: p.gid,
                    effect_state: p.effect_state,
                    pk: p.is_pkmode_on,
                    speed: p.speed,
                }
            } else if let Some(p) = packet.downcast_ref::<PacketZcNotifyStandEntryNoHp>() {
                Jx::NewEntry {
                    gid: p.gid,
                    effect_state: p.effect_state,
                    pk: p.is_pkmode_on,
                    speed: p.speed,
                }
            } else if let Some(p) = packet.downcast_ref::<PacketZcParChange>() {
                if p.var_id != StatusTypes::Speed.value() as u16 {
                    continue;
                }
                Jx::ParSpeed(p.count)
            } else {
                continue;
            };
            out.push((to, found));
        }
    }
    out
}

fn state(effect_state: i32, pk: bool) -> Jx {
    Jx::State {
        aid: CHAR_ID,
        effect_state,
        pk,
    }
}

fn mode(pk: u8, mounted: u8, walking: u8, speed: i16) -> Jx {
    Jx::Mode {
        aid: CHAR_ID,
        pk,
        mounted,
        walking,
        speed,
    }
}

fn stamina(stamina: u16) -> Jx {
    Jx::Stamina { stamina, max: 100 }
}

fn world_with(setup: impl FnOnce(&mut Character)) -> World {
    crate::tests::common::before_all();
    let mut character = idle_character();
    setup(&mut character);
    World::with_character(character)
}

fn sent(world: &World) -> Vec<(To, Jx)> {
    collect(&world.sent())
}

fn set_pk(world: &World, on: bool) {
    world.character(|server, character| server.character_service().set_pk_mode(character, on));
}

fn set_mounted(world: &World, mount: bool) {
    world.character(|server, character| server.character_service().set_mounted(character, mount));
}

fn mounted(world: &World) -> bool {
    world.character(|_, character| character.move_mode.mounted)
}

fn step(world: &World) -> StepOutcome {
    world.character(|server, character| server.character_service().on_character_step(character))
}

fn regen_stamina(world: &World, tick: u128) {
    world.character(|server, character| server.character_service().regen_stamina(character, tick));
}

fn cfg() -> MoveModeWuxiaConfig {
    move_mode_config()
}

fn model(setup: impl FnOnce(&mut MoveMode)) -> MoveMode {
    let mut move_mode = MoveMode::new(&cfg());
    setup(&mut move_mode);
    move_mode
}

fn outcome(stamina_changed: bool, walking_changed: bool) -> StepOutcome {
    StepOutcome {
        stamina_changed,
        walking_changed,
    }
}

// ---- B: model ----

#[test]
fn move_mode_new_starts_full_and_idle() {
    let move_mode = MoveMode::new(&cfg());
    assert_eq!(move_mode.stamina, 100);
    assert_eq!((move_mode.pk_mode, move_mode.mounted, move_mode.walking), (false, false, false));
    assert_eq!(move_mode.speed_percent(&cfg()), 0);
}

#[test]
fn move_mode_step_without_pk_does_not_drain() {
    let mut move_mode = model(|_| {});
    assert_eq!(move_mode.on_step(&cfg()), outcome(false, false));
    assert_eq!(move_mode.stamina, 100);
}

#[test]
fn move_mode_step_with_pk_drains_per_cell() {
    let mut move_mode = model(|m| m.pk_mode = true);
    assert_eq!(move_mode.on_step(&cfg()), outcome(true, false));
    assert_eq!(move_mode.stamina, 99);
}

#[test]
fn move_mode_step_to_zero_forces_walk() {
    let mut move_mode = model(|m| {
        m.pk_mode = true;
        m.stamina = 1;
    });
    assert_eq!(move_mode.on_step(&cfg()), outcome(true, true));
    assert_eq!((move_mode.stamina, move_mode.walking), (0, true));
}

#[test]
fn move_mode_walking_step_does_not_drain() {
    let mut move_mode = model(|m| {
        m.pk_mode = true;
        m.walking = true;
        m.stamina = 0;
    });
    assert_eq!(move_mode.on_step(&cfg()), outcome(false, false));
    assert_eq!((move_mode.stamina, move_mode.walking), (0, true));
    move_mode.stamina = 7;
    assert_eq!(move_mode.on_step(&cfg()), outcome(false, false));
    assert_eq!(move_mode.stamina, 7);
}

#[test]
fn move_mode_mounted_step_uses_mounted_drain() {
    let mut move_mode = model(|m| {
        m.pk_mode = true;
        m.mounted = true;
    });
    move_mode.on_step(&cfg());
    assert_eq!(move_mode.stamina, 98);
}

#[test]
fn move_mode_drain_saturates_at_zero() {
    let mut move_mode = model(|m| {
        m.pk_mode = true;
        m.mounted = true;
        m.stamina = 1;
    });
    assert_eq!(move_mode.on_step(&cfg()), outcome(true, true));
    assert_eq!((move_mode.stamina, move_mode.walking), (0, true));
}

#[test]
fn move_mode_regen_without_pk_while_moving() {
    let mut move_mode = model(|m| {
        m.stamina = 50;
        m.last_stamina_regen_at = T - 1000;
    });
    assert_eq!(move_mode.regen(&cfg(), T, T), outcome(true, false));
    assert_eq!((move_mode.stamina, move_mode.last_stamina_regen_at), (55, T));
}

#[test]
fn move_mode_no_regen_with_pk_while_moving() {
    let mut move_mode = model(|m| {
        m.pk_mode = true;
        m.stamina = 50;
    });
    assert_eq!(move_mode.regen(&cfg(), T, T - 999), outcome(false, false));
    assert_eq!(move_mode.stamina, 50);
}

#[test]
fn move_mode_regen_with_pk_when_standing() {
    let mut move_mode = model(|m| {
        m.pk_mode = true;
        m.stamina = 50;
    });
    assert_eq!(move_mode.regen(&cfg(), T, T - 1000), outcome(true, false));
    assert_eq!(move_mode.stamina, 55);
}

#[test]
fn move_mode_regen_waits_for_interval() {
    let mut move_mode = model(|m| {
        m.stamina = 50;
        m.last_stamina_regen_at = T - 999;
    });
    assert_eq!(move_mode.regen(&cfg(), T, 0), outcome(false, false));
    assert_eq!(move_mode.stamina, 50);
    assert_eq!(move_mode.regen(&cfg(), T + 1, 0), outcome(true, false));
    assert_eq!(move_mode.stamina, 55);
}

#[test]
fn move_mode_regen_caps_at_max() {
    let mut move_mode = model(|m| m.stamina = 98);
    assert_eq!(move_mode.regen(&cfg(), T, 0), outcome(true, false));
    assert_eq!(move_mode.stamina, 100);
    assert_eq!(move_mode.regen(&cfg(), T + 1000, 0), outcome(false, false));
    assert_eq!(move_mode.stamina, 100);
}

#[test]
fn move_mode_walking_ends_at_recover_threshold() {
    assert_eq!(MoveMode::recover_threshold(&cfg()), 10);
    let rounded_up = MoveModeWuxiaConfig { max_stamina: 101, ..cfg() };
    assert_eq!(MoveMode::recover_threshold(&rounded_up), 11);
    let mut move_mode = model(|m| {
        m.walking = true;
        m.stamina = 0;
    });
    assert_eq!(move_mode.regen(&cfg(), T, 0), outcome(true, false));
    assert_eq!((move_mode.stamina, move_mode.walking), (5, true));
    assert_eq!(move_mode.regen(&cfg(), T + 1000, 0), outcome(true, true));
    assert_eq!((move_mode.stamina, move_mode.walking), (10, false));
}

#[test]
fn move_mode_speed_percent_combines() {
    let percent = |mounted, walking| {
        model(|m| {
            m.mounted = mounted;
            m.walking = walking;
        })
        .speed_percent(&cfg())
    };
    assert_eq!(percent(false, false), 0);
    assert_eq!(percent(true, false), 30);
    assert_eq!(percent(false, true), -50);
    assert_eq!(percent(true, true), -20);
}

// ---- C: speed ----

fn snapshot_speed(world: &World) -> u16 {
    world.character(|server, character| server.server_service().character_snapshot(character, T).speed())
}

#[test]
fn snapshot_speed_mounted() {
    let world = world_with(|c| c.move_mode.mounted = true);
    assert_eq!(snapshot_speed(&world), 115);
}

#[test]
fn snapshot_speed_walking() {
    let world = world_with(|c| c.move_mode.walking = true);
    assert_eq!(snapshot_speed(&world), 300);
}

#[test]
fn snapshot_speed_mounted_then_slow() {
    let world = world_with(|c| {
        c.move_mode.mounted = true;
        c.status_effects
            .apply(with_magnitude(StatusEffect::Slow, 3000, -30), &status_cfg(), T);
    });
    assert_eq!(snapshot_speed(&world), 164);
}

#[test]
fn speed_sent_to_client_stays_base_when_mounted() {
    let world = world_with(|c| c.move_mode.mounted = true);
    assert_eq!(snapshot_speed(&world), 115);
    world.character(|server, character| {
        server.character_service().reload_client_side_status(character);
        server.character_service().character_join_map_effect(character);
    });
    let packets = sent(&world);
    let speeds: Vec<i32> = packets
        .iter()
        .filter_map(|(_, packet)| match packet {
            Jx::ParSpeed(speed) => Some(*speed),
            Jx::NewEntry { speed, .. } => Some(*speed as i32),
            _ => None,
        })
        .collect();
    assert_eq!(speeds, vec![150, 150], "{packets:?}");
}

// ---- D: requests ----

#[test]
fn pk_mode_on_notifies_area() {
    let world = world_with(|_| {});
    set_pk(&world, true);
    assert!(world.character(|_, character| character.move_mode.pk_mode));
    assert_eq!(sent(&world), vec![(AT_CHAR, state(0, true)), (AT_CHAR, mode(1, 0, 0, 0))]);
}

#[test]
fn pk_mode_same_value_sends_nothing() {
    let world = world_with(|_| {});
    set_pk(&world, false);
    set_mounted(&world, false);
    assert_eq!(sent(&world), vec![]);
    set_pk(&world, true);
    set_mounted(&world, true);
    assert!(!sent(&world).is_empty());
    set_pk(&world, true);
    set_mounted(&world, true);
    assert_eq!(sent(&world), vec![]);
}

#[test]
fn mount_notifies_area_with_riding_bit() {
    let world = world_with(|_| {});
    set_mounted(&world, true);
    assert!(mounted(&world));
    assert_eq!(
        sent(&world),
        vec![(AT_CHAR, state(RIDING, false)), (AT_CHAR, mode(0, 1, 0, 30))]
    );
}

#[test]
fn mount_refused_when_dead() {
    let world = world_with(|c| c.status.hp = 0);
    set_mounted(&world, true);
    assert!(!mounted(&world));
    assert_eq!(sent(&world), vec![]);
}

#[test]
fn mount_refused_on_forbidden_map() {
    let world = world_with(|c| c.set_current_map(NO_MOUNT_MAP.to_string(), 0));
    set_mounted(&world, true);
    assert!(!mounted(&world));
    assert_eq!(sent(&world), vec![]);
}

#[test]
fn mount_requires_configured_item() {
    let world = world_with(|_| {});
    let item_id = GlobalConfigService::instance().get_item_by_name("Red_Potion").id;
    let requiring = MoveModeWuxiaConfig {
        mount_required_item_ids: vec![item_id],
        ..cfg()
    };
    let try_mount = || {
        world.character(|server, character| server.character_service().set_mounted_with(&requiring, character, true));
    };
    try_mount();
    assert!(!mounted(&world));
    assert_eq!(sent(&world), vec![]);
    let index = world.character(|_, character| add_item_in_inventory(character, "Red_Potion"));
    try_mount();
    assert!(mounted(&world));
    assert_eq!(
        world.character(|_, character| character.inventory[index].as_ref().map(|item| (item.item_id, item.amount))),
        Some((item_id, 1))
    );
}

#[test]
fn dismount_clears_riding_bit() {
    let world = world_with(|c| c.move_mode.mounted = true);
    set_mounted(&world, false);
    assert!(!mounted(&world));
    assert_eq!(sent(&world), vec![(AT_CHAR, state(0, false)), (AT_CHAR, mode(0, 0, 0, 0))]);
}

#[test]
fn death_dismounts() {
    let world = world_with(|c| {
        c.move_mode.mounted = true;
        c.move_mode.pk_mode = true;
        c.move_mode.stamina = 40;
    });
    let died = world.character(|server, character| server.character_service().take_damage(character, 1000));
    assert!(died);
    assert!(!mounted(&world));
    let packets = sent(&world);
    assert!(packets.contains(&(AT_CHAR, state(0, true))), "{packets:?}");
    assert!(packets.contains(&(AT_CHAR, mode(1, 0, 0, 0))), "{packets:?}");
    world.character(|_, character| {
        assert!(character.move_mode.pk_mode);
        assert_eq!(character.move_mode.stamina, 40);
    });
}

#[test]
fn status_change_keeps_riding_and_pk_bits() {
    let world = world_with(|c| {
        c.move_mode.mounted = true;
        c.move_mode.pk_mode = true;
    });
    world.apply(application(StatusEffect::Stun, 1500), T);
    assert_eq!(sent(&world), vec![(AT_CHAR, state(RIDING, true))]);
    world.character(|server, character| server.server_service().character_expire_status_effects(character, T + 1500));
    assert_eq!(sent(&world), vec![(AT_CHAR, state(RIDING, true))]);
}

fn change_map(world: &World, map_name: &str) {
    let key = MapInstanceKey::new(map_name.to_string(), 0);
    world.character(|server, character| {
        server
            .character_service()
            .change_map(&key, Position { x: 50, y: 50, dir: 0 }, character)
    });
}

#[test]
fn change_map_to_forbidden_map_dismounts() {
    let world = world_with(|c| c.move_mode.mounted = true);
    change_map(&world, "prontera");
    assert!(mounted(&world));
    assert!(!sent(&world).contains(&(AT_CHAR, mode(0, 0, 0, 0))));
    change_map(&world, NO_MOUNT_MAP);
    assert!(!mounted(&world));
    let packets = sent(&world);
    assert!(packets.contains(&(AT_CHAR, state(0, false))), "{packets:?}");
    assert!(packets.contains(&(AT_CHAR, mode(0, 0, 0, 0))), "{packets:?}");
}

// ---- D: notifications ----

#[test]
fn step_sends_stamina_and_walk_mode() {
    let world = world_with(|_| {});
    assert_eq!(step(&world), outcome(false, false));
    assert_eq!(sent(&world), vec![]);
    world.character(|_, character| character.move_mode.pk_mode = true);
    step(&world);
    assert_eq!(sent(&world), vec![(TO_SELF, stamina(99))]);
    world.character(|_, character| character.move_mode.stamina = 1);
    assert_eq!(step(&world), outcome(true, true));
    assert_eq!(sent(&world), vec![(TO_SELF, stamina(0)), (AT_CHAR, mode(1, 0, 1, -50))]);
}

#[test]
fn regen_sends_stamina_and_run_mode() {
    let world = world_with(|c| {
        c.move_mode.walking = true;
        c.move_mode.stamina = 0;
    });
    regen_stamina(&world, T);
    assert_eq!(sent(&world), vec![(TO_SELF, stamina(5))]);
    regen_stamina(&world, T + 999);
    assert_eq!(sent(&world), vec![]);
    regen_stamina(&world, T + 1000);
    assert_eq!(sent(&world), vec![(TO_SELF, stamina(10)), (AT_CHAR, mode(0, 0, 0, 0))]);
}

#[test]
fn no_stamina_regen_with_pk_during_a_slow_walk() {
    let world = world_with(|c| {
        c.move_mode.pk_mode = true;
        c.move_mode.stamina = 50;
        c.movements = vec![Movement::new(51, 50, T + 5000)];
    });
    regen_stamina(&world, T);
    assert_eq!(sent(&world), vec![]);
    world.character(|_, character| character.movements = vec![]);
    regen_stamina(&world, T);
    assert_eq!(sent(&world), vec![(TO_SELF, stamina(55))]);
}

fn insert_rider(world: &World, mounted: bool, pk_mode: bool) {
    let mut other = idle_character();
    other.char_id = OTHER_CHAR_ID;
    other.account_id += 1;
    other.x = 52;
    other.move_mode.mounted = mounted;
    other.move_mode.pk_mode = pk_mode;
    let map_item = other.to_map_item();
    world.server.state_mut().insert_character(other);
    world.map_instance.state_mut().insert_item(map_item);
    world.map_instance.publish_view();
}

fn load_fov(world: &World) -> Vec<(To, Jx)> {
    let view = world.map_instance.view();
    world.character(|server, character| {
        server
            .character_service()
            .load_units_in_fov(server.state(), character, view.as_ref(), T)
    });
    sent(world)
}

#[test]
fn entering_view_sends_move_mode_and_riding_bit() {
    let world = world_with(|_| {});
    insert_rider(&world, true, true);
    let entry = Jx::Stand {
        gid: OTHER_CHAR_ID,
        effect_state: RIDING,
        pk: true,
        speed: 150,
    };
    let other_mode = Jx::Mode {
        aid: OTHER_CHAR_ID,
        pk: 1,
        mounted: 1,
        walking: 0,
        speed: 30,
    };
    assert_eq!(load_fov(&world), vec![(TO_SELF, entry), (TO_SELF, other_mode)]);
}

#[test]
fn entering_view_of_a_plain_character_has_no_bits() {
    let world = world_with(|_| {});
    insert_rider(&world, false, false);
    let entry = Jx::Stand {
        gid: OTHER_CHAR_ID,
        effect_state: 0,
        pk: false,
        speed: 150,
    };
    let other_mode = Jx::Mode {
        aid: OTHER_CHAR_ID,
        pk: 0,
        mounted: 0,
        walking: 0,
        speed: 0,
    };
    assert_eq!(load_fov(&world), vec![(TO_SELF, entry), (TO_SELF, other_mode)]);
}

#[test]
fn entering_view_new_entry_carries_riding_bit() {
    let world = world_with(|c| {
        c.move_mode.mounted = true;
        c.move_mode.pk_mode = true;
    });
    world.character(|server, character| server.character_service().character_join_map_effect(character));
    let entry = Jx::NewEntry {
        gid: CHAR_ID,
        effect_state: RIDING,
        pk: true,
        speed: 150,
    };
    let notifications = world.sent();
    assert_eq!(collect(&notifications), vec![(AT_CHAR, entry), (AT_CHAR, mode(1, 1, 0, 30))]);
    // The client frames on PacketLength, so it must end where the next packet
    // starts.
    let Notification::Area(area) = &notifications[0] else {
        panic!("expected an area notification");
    };
    let bytes = area.serialized_packet();
    let entry_len = u16::from_le_bytes([bytes[2], bytes[3]]) as usize;
    assert_eq!(bytes[entry_len..entry_len + 2], [0x03, 0x7A]);
}

#[test]
fn map_loaded_sends_stamina_and_move_mode() {
    let world = world_with(|_| {});
    world.server.add_to_next_tick(GameEvent::CharacterLoadedFromClientSide(CHAR_ID));
    world.game_tick(T);
    let packets: Vec<(To, Jx)> = sent(&world)
        .into_iter()
        .filter(|(_, packet)| matches!(packet, Jx::Stamina { .. } | Jx::Mode { .. }))
        .collect();
    assert_eq!(packets, vec![(TO_SELF, stamina(100)), (TO_SELF, mode(0, 0, 0, 0))]);
}

#[test]
fn movement_iteration_drains_stamina_per_cell() {
    let world = world_with(|c| c.move_mode.pk_mode = true);
    world.walk(T);
    for step in 1..=3 {
        world.movement_tick(T + step * 150);
    }
    world.character(|_, character| {
        assert_eq!((character.x, character.is_moving()), (53, false));
        assert_eq!(character.move_mode.stamina, 97);
    });
}

#[test]
fn stamina_running_out_mid_walk_slows_the_next_cell() {
    let world = world_with(|c| {
        c.move_mode.pk_mode = true;
        c.move_mode.stamina = 1;
    });
    world.walk(T);
    world.movement_tick(T + 150);
    world.character(|_, character| {
        assert!(character.move_mode.walking);
        let next = character.peek_movement().unwrap().move_at();
        assert_eq!(next, T + 150 + Movement::delay(300, false));
    });
}

#[test]
fn move_mode_events_are_handled_by_the_game_loop() {
    let world = world_with(|_| {});
    world.server.add_to_next_tick(GameEvent::CharacterSetPkMode(CharacterSetPkMode {
        char_id: CHAR_ID,
        on: true,
    }));
    world.server.add_to_next_tick(GameEvent::CharacterSetMount(CharacterSetMount {
        char_id: CHAR_ID,
        mount: true,
    }));
    world.game_tick(T);
    world.character(|_, character| assert_eq!((character.move_mode.pk_mode, character.move_mode.mounted), (true, true)));
}

#[test]
fn move_mode_events_for_a_departed_character_are_ignored() {
    let world = world_with(|_| {});
    let departed = CHAR_ID + 50;
    world.server.add_to_next_tick(GameEvent::CharacterSetPkMode(CharacterSetPkMode {
        char_id: departed,
        on: true,
    }));
    world.server.add_to_next_tick(GameEvent::CharacterSetMount(CharacterSetMount {
        char_id: departed,
        mount: true,
    }));
    world.server.add_to_next_tick(GameEvent::CharacterSetPkMode(CharacterSetPkMode {
        char_id: CHAR_ID,
        on: true,
    }));
    world.game_tick(T);
    assert!(world.character(|_, character| character.move_mode.pk_mode));
}

// ---- E: requests ----

#[test]
fn handle_jx_pk_mode_and_mount_requests() {
    let packetver = 20120307;
    for (flag, expected) in [(1, true), (0, false), (2, true)] {
        let packet = parse(&[0x00, 0x7A, flag], packetver);
        let packet = packet.as_any().downcast_ref::<PacketCzJxPkMode>().unwrap();
        match jx_pk_mode_event(CHAR_ID, packet) {
            GameEvent::CharacterSetPkMode(event) => assert_eq!(
                event,
                CharacterSetPkMode {
                    char_id: CHAR_ID,
                    on: expected
                }
            ),
            _ => panic!("expected CharacterSetPkMode"),
        }
        let packet = parse(&[0x01, 0x7A, flag], packetver);
        let packet = packet.as_any().downcast_ref::<PacketCzJxMount>().unwrap();
        match jx_mount_event(CHAR_ID, packet) {
            GameEvent::CharacterSetMount(event) => assert_eq!(
                event,
                CharacterSetMount {
                    char_id: CHAR_ID,
                    mount: expected
                }
            ),
            _ => panic!("expected CharacterSetMount"),
        }
    }
}
