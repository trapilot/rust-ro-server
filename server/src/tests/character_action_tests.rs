use std::net::SocketAddr;
use std::sync::Arc;

use models::enums::EnumWithNumberValue;
use models::enums::action::ActionType;
use models::enums::skill_enums::SkillEnum;
use models::status::KnownSkill;
use movement::Movable;
use movement::path::in_attack_range;
use movement::position::Position;
use packets::packets::{
    Packet, PacketCzRequestAct, PacketCzRequestMove, PacketCzStatusChange, PacketCzUpgradeSkillLevel, PacketCzUseSkill,
    PacketCzUseSkillToGround, PacketZcAttackFailureForDistance, PacketZcMsgStateChange, PacketZcMsgStateChange2, PacketZcNotifyAct,
    PacketZcNotifyMove, PacketZcNotifyStandEntry, PacketZcStopMove, PacketZcUseSkillAck,
};

use crate::server::model::action::Damage;
use crate::server::model::connection::Connection;
use crate::server::model::events::game_event::{
    CharacterAttack, CharacterUseSkill, CharacterUseSkillToGround, ChasePurpose, GameEvent, MovementKind,
};
use crate::server::model::request::Request;
use crate::server::model::session::Session;
use crate::server::model::warp::Warp;
use crate::server::request_handler::action::action::handle_action;
use crate::server::request_handler::action::character::{handle_player_skill_allocation, handle_player_status_change};
use crate::server::request_handler::action::skill::{handle_use_skill, handle_use_skill_to_ground};
use crate::server::request_handler::movement::handle_char_move;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::state::character::CharacterAction;
use crate::tests::action_harness::*;
use crate::tests::common::character_helper::equip_item_from_name;
use crate::tests::common::create_mpsc;

fn request_for<'a>(char_id: u32, packet: &'a dyn Packet) -> Request<'static, 'a> {
    let (connection, _outbound) = Connection::detached(1, SocketAddr::from(([127, 0, 0, 1], 40000)), 1);
    let (notification_sender, _) = create_mpsc();
    let mut session = Session::create_empty(2000000, 0, 0, 0);
    session.char_id = Some(char_id);
    let mut request = Request::new(
        GlobalConfigService::instance().config(),
        None,
        connection,
        packet,
        notification_sender,
    );
    request.set_session(Arc::new(session));
    request
}

fn damage_on(char_id: u32, damage: u32, tick: u128) -> Damage {
    Damage {
        target_id: char_id,
        attacker_id: MOB_ID,
        damage,
        attacked_at: tick,
        damage_motion: 288,
    }
}

fn swings(world: &World, char_id: u32) -> usize {
    sent_packets::<PacketZcNotifyAct>(world, PacketZcNotifyAct::PACKET_ID)
        .iter()
        .filter(|(_, act)| act.gid == char_id && act.action == ActionType::Attack.value() as u8)
        .count()
}

fn chases(events: &[GameEvent]) -> Vec<&MovementKind> {
    events
        .iter()
        .filter_map(|event| match event {
            GameEvent::CharacterMove(movement) if matches!(movement.kind, MovementKind::Chase { .. }) => Some(&movement.kind),
            _ => None,
        })
        .collect()
}

fn run_ticks(world: &World, from: u128, count: u128, game_every: u128) -> Vec<GameEvent> {
    let mut forwarded = vec![];
    for i in 0..count {
        let tick = from + i * 20;
        if i % game_every == 0 {
            forwarded.extend(game_tick(world, tick));
        }
        move_tick(world, tick);
    }
    forwarded
}

fn start_walk(world: &World, id: u32, requested_at: u128, tick: u128, to: (u16, u16)) {
    request_walk(world, id, requested_at, to.0, to.1);
    move_tick(world, tick);
}

#[test]
fn chase_then_attack_without_resend() {
    let world = world(&[], Some((20, 10)));
    let id = add_char(&world, 10, 10);
    request_attack(&world, id, T0, true);

    let forwarded = run_ticks(&world, T0, 150, 2);

    assert_eq!(chases(&forwarded).len(), 1);
    assert_eq!(position(&world, id), (18, 10));
    assert!(with(&world, id, |c| c.is_attacking()));
    assert!(swings(&world, id) >= 1);
}

#[test]
fn attack_during_walk_chases_and_swings() {
    let world = world(&[], Some((10, 25)));
    let id = add_char(&world, 10, 10);
    start_walk(&world, id, T0, T0, (30, 10));
    for i in 1..=15 {
        move_tick(&world, T0 + i * 20);
    }
    assert!(with(&world, id, |c| c.is_moving()));

    request_attack(&world, id, T0 + 300, true);
    let forwarded = run_ticks(&world, T0 + 320, 250, 2);

    assert!(with(&world, id, |c| c.is_attacking()));
    assert!(matches!(
        chases(&forwarded).first(),
        Some(MovementKind::Chase {
            target_id: MOB_ID,
            target_x: 10,
            target_y: 25,
            purpose: ChasePurpose::Attack,
            ..
        })
    ));
    assert!(swings(&world, id) >= 1);
}

#[test]
fn unreachable_walk_is_ignored() {
    let ring: Vec<(u16, u16)> = (29..=31)
        .flat_map(|x| (29..=31).map(move |y| (x, y)))
        .filter(|cell| *cell != (30, 30))
        .collect();
    let world = world(&ring, Some((12, 10)));
    let id = add_char(&world, 10, 10);
    give_attack(&world, id, T0);

    start_walk(&world, id, T0 + 5, T0 + 10, (30, 30));

    assert!(player_moves(&world).is_empty());
    assert!(with(&world, id, |c| c.is_attacking() && !c.is_moving()));
}

#[test]
fn handle_char_move_drops_invalid_destination() {
    let world = world(&[(40, 10)], None);
    let id = add_char(&world, 10, 10);

    for (x, y) in [(40, 10), (120, 10)] {
        let mut packet = PacketCzRequestMove::new();
        packet.set_dest(Position { x, y, dir: 0 }.to_pos());
        packet.fill_raw();
        handle_char_move(&world.ctx.server, request_for(id, &packet));
    }

    assert!(world.ctx.server.pop_movement_task().is_none());
    assert_eq!(with(&world, id, |c| c.timing.get_last_move_request_tick()), 0);

    let mut packet = PacketCzRequestMove::new();
    packet.set_dest(Position { x: 50, y: 10, dir: 0 }.to_pos());
    packet.fill_raw();
    handle_char_move(&world.ctx.server, request_for(id, &packet));
    assert_eq!(world.ctx.server.pop_movement_task().map(|events| events.len()), Some(1));
}

#[test]
fn new_walk_keeps_in_flight_step() {
    let world = world(&[], None);
    let id = add_char(&world, 5, 5);
    with(&world, id, |c| {
        c.set_last_moved_at(T0);
        c.movements = vec![
            movement::Movement::new(8, 5, T0 + 450),
            movement::Movement::new(7, 5, T0 + 300),
            movement::Movement::new(6, 5, T0 + 150),
        ];
    });

    start_walk(&world, id, T0 + 50, T0 + 60, (6, 9));

    let (x, y, move_at) = next_step(&world, id).unwrap();
    assert_eq!((x, y, move_at), (6, 5, T0 + 150));
    let remaining: Vec<(u16, u16)> = with(&world, id, |c| {
        c.movements.iter().rev().map(|m| (m.position().x, m.position().y)).collect()
    });
    assert_eq!(remaining, vec![(6, 5), (6, 6), (6, 7), (6, 8), (6, 9)]);
    assert_eq!(with(&world, id, |c| c.last_moved_at), T0);
    let moves = player_moves(&world);
    assert_eq!(moves.len(), 1);
    assert_eq!(moves[0].move_data, move_data((6, 5), (6, 9)));
}

#[test]
fn walk_requests_coalesce_per_tick() {
    let world = world(&[], None);
    let id = add_char(&world, 10, 10);
    for (requested_at, x, y) in [(3, 20, 10), (9, 10, 20), (1, 30, 10), (7, 10, 30), (5, 40, 10)] {
        request_walk(&world, id, T0 + requested_at, x, y);
    }

    move_tick(&world, T0 + 20);

    let moves = player_moves(&world);
    assert_eq!(moves.len(), 1);
    assert_eq!(moves[0].move_data, move_data((10, 10), (10, 20)));
}

fn pop_ticks(world: &World, t0: u128, total: u128, cells: &[(u16, u16)]) -> Vec<Option<u128>> {
    let mut found = vec![None; cells.len()];
    for i in 0..total {
        let tick = t0 + i * 20;
        move_tick(world, tick);
        let at = position(world, CHAR_ID);
        for (index, cell) in cells.iter().enumerate() {
            if found[index].is_none() && *cell == at {
                found[index] = Some(tick);
            }
        }
    }
    found
}

fn expected_pop_tick(t0: u128, step: u128, delay: u128) -> u128 {
    t0 + (step * delay).div_ceil(20) * 20
}

#[test]
fn step_schedule_does_not_drift() {
    let t0 = 10_000;
    let straight = world(&[], None);
    add_char(&straight, 10, 10);
    request_walk(&straight, CHAR_ID, t0, 25, 10);
    let cells: Vec<(u16, u16)> = (1..=15).map(|k| (10 + k, 10)).collect();
    let found = pop_ticks(&straight, t0, 140, &cells);
    for (index, tick) in found.iter().enumerate() {
        assert_eq!(
            *tick,
            Some(expected_pop_tick(t0, index as u128 + 1, 150)),
            "straight step {}",
            index + 1
        );
    }

    let diagonal = world(&[], None);
    add_char(&diagonal, 10, 10);
    request_walk(&diagonal, CHAR_ID, t0, 20, 20);
    let cells: Vec<(u16, u16)> = (1..=10).map(|k| (10 + k, 10 + k)).collect();
    let found = pop_ticks(&diagonal, t0, 140, &cells);
    for (index, tick) in found.iter().enumerate() {
        assert_eq!(
            *tick,
            Some(expected_pop_tick(t0, index as u128 + 1, 210)),
            "diagonal step {}",
            index + 1
        );
    }
}

#[test]
fn walk_waits_for_canmove_tick() {
    let world = world(&[], None);
    let id = add_char(&world, 10, 10);
    with(&world, id, |c| c.timing.set_canmove_tick(T0 + 480));
    request_walk(&world, id, T0, 20, 10);

    for i in 0..24 {
        move_tick(&world, T0 + i * 20);
    }
    assert!(player_moves(&world).is_empty());
    assert!(with(&world, id, |c| !c.is_moving()));

    move_tick(&world, T0 + 480);

    assert_eq!(player_moves(&world).len(), 1);
    assert_eq!(next_step(&world, id), Some((11, 10, T0 + 480 + 150)));
    assert_eq!(with(&world, id, |c| c.last_moved_at), T0 + 480);
}

fn flinch(world: &World, id: u32, damage: u32, tick: u128) {
    let damage = damage_on(id, damage, tick);
    with(world, id, |c| {
        world.ctx.server.character_service().flinch_on_damage(c, &damage, tick);
    });
}

#[test]
fn flinch_stops_at_nearest_cell() {
    let world = world(&[], Some((60, 60)));
    let id = add_char(&world, 10, 10);
    start_walk(&world, id, T0, T0, (20, 10));
    give_attack(&world, id, T0 - 10);
    give_pending_skill(&world, id, T0 - 10);

    flinch(&world, id, 10, T0 + 45);

    assert_eq!(position(&world, id), (10, 10));
    assert!(with(&world, id, |c| !c.is_moving()
        && c.is_attacking()
        && !c.has_pending_skill()));
    let stops = sent_packets::<PacketZcStopMove>(&world, PacketZcStopMove::PACKET_ID);
    assert_eq!(stops.len(), 1);
    assert_eq!((stops[0].1.x_pos, stops[0].1.y_pos), (10, 10));

    let later = T0 + 2_000;
    start_walk(&world, id, later, later, (20, 10));
    flinch(&world, id, 10, later + 105);
    assert_eq!(position(&world, id), (11, 10));
    assert!(with(&world, id, |c| !c.is_moving()));
}

#[test]
fn miss_keeps_pending_skill() {
    let world = world(&[], None);
    let id = add_char(&world, 10, 10);
    start_walk(&world, id, T0, T0, (20, 10));
    give_pending_skill(&world, id, T0 - 10);

    flinch(&world, id, 0, T0 + 45);

    assert!(with(&world, id, |c| c.has_pending_skill() && c.is_moving()));
    assert_eq!(with(&world, id, |c| c.get_canmove_tick()), 0);
}

#[test]
fn sit_works_after_flinch_stop() {
    let world = world(&[], None);
    let id = add_char(&world, 10, 10);
    start_walk(&world, id, T0, T0, (20, 10));
    flinch(&world, id, 10, T0 + 45);

    with(&world, id, |c| world.ctx.server.character_service().sit(c, T0 + 60));

    assert!(with(&world, id, |c| c.is_sitting() && !c.is_moving()));
}

#[test]
fn sit_while_walking_stops_then_sits() {
    let world = world(&[], None);
    let id = add_char(&world, 10, 10);
    start_walk(&world, id, T0, T0, (20, 10));

    with(&world, id, |c| world.ctx.server.character_service().sit(c, T0 + 45));

    assert_eq!(position(&world, id), (10, 10));
    assert!(with(&world, id, |c| c.is_sitting() && !c.is_moving()));
    assert_eq!(sent_packets::<PacketZcStopMove>(&world, PacketZcStopMove::PACKET_ID).len(), 1);
}

#[test]
fn sit_and_stand_are_broadcast_to_area() {
    let world = world(&[], None);
    let id = add_char(&world, 10, 10);
    add_char_with_id(&world, CHAR_ID + 1, 11, 10);

    with(&world, id, |c| world.ctx.server.character_service().sit(c, T0));

    let acts = sent_packets::<PacketZcNotifyAct>(&world, PacketZcNotifyAct::PACKET_ID);
    assert_eq!(acts.len(), 1);
    assert_eq!(acts[0].0, Delivery::Area);
    assert_eq!(acts[0].1.action, ActionType::Sit.value() as u8);
    assert_eq!(acts[0].1.gid, id);
    let icons = sent_packets::<PacketZcMsgStateChange2>(&world, PacketZcMsgStateChange2::PACKET_ID);
    assert_eq!(icons.len(), 1);
    assert_eq!(icons[0].0, Delivery::Char(id));

    clear_packets(&world);
    with(&world, id, |c| world.ctx.server.character_service().stand(c));

    let acts = sent_packets::<PacketZcNotifyAct>(&world, PacketZcNotifyAct::PACKET_ID);
    assert_eq!(acts.len(), 1);
    assert_eq!(acts[0].0, Delivery::Area);
    assert_eq!(acts[0].1.action, ActionType::Stand.value() as u8);
    let icons = sent_packets::<PacketZcMsgStateChange>(&world, PacketZcMsgStateChange::PACKET_ID);
    assert_eq!(icons.len(), 1);
    assert_eq!(icons[0].0, Delivery::Char(id));
}

#[test]
fn single_attack_action_swings_once() {
    let world = world(&[], Some((11, 10)));
    let id = add_char(&world, 10, 10);
    let mut packet = PacketCzRequestAct::new();
    packet.set_target_gid(MOB_ID);
    packet.set_action(ActionType::Attack.value() as u8);
    packet.fill_raw();

    handle_action(&world.ctx.server, request_for(id, &packet));

    let queued = drain_server_events(&world);
    assert_eq!(queued.len(), 1);
    assert!(matches!(
        &queued[0],
        GameEvent::CharacterAttack(CharacterAttack {
            target_id: MOB_ID,
            repeat: false,
            ..
        })
    ));
    world.ctx.server.add_to_next_tick(queued[0].clone());
    game_tick(&world, T0);
    game_tick(&world, T0 + 40);
    assert_eq!(swings(&world, id), 1);
    assert!(with(&world, id, |c| !c.is_attacking() && c.is_idle()));
}

#[test]
fn unreachable_chase_sends_attack_failure() {
    let ring: Vec<(u16, u16)> = (19..=21)
        .flat_map(|x| (9..=11).map(move |y| (x, y)))
        .filter(|cell| *cell != (20, 10))
        .collect();
    let world = world(&ring, Some((20, 10)));
    let id = add_char(&world, 10, 10);
    request_attack(&world, id, T0, true);

    game_tick(&world, T0);
    move_tick(&world, T0);

    let failures = sent_packets::<PacketZcAttackFailureForDistance>(&world, PacketZcAttackFailureForDistance::PACKET_ID);
    assert_eq!(failures.len(), 1);
    let (delivery, failure) = &failures[0];
    assert_eq!(*delivery, Delivery::Char(id));
    assert_eq!(
        (
            failure.target_aid,
            failure.target_xpos,
            failure.target_ypos,
            failure.x_pos,
            failure.y_pos,
            failure.current_att_range
        ),
        (MOB_ID, 20, 10, 10, 10, 1)
    );
    assert!(with(&world, id, |c| !c.is_attacking() && !c.is_moving()));
    assert!(player_moves(&world).is_empty());
}

#[test]
fn chase_replans_only_when_target_cell_changes() {
    let world = world(&[], Some((20, 10)));
    let id = add_char(&world, 10, 10);
    request_attack(&world, id, T0, true);

    assert_eq!(chases(&game_tick(&world, T0)).len(), 1);
    move_tick(&world, T0);
    assert!(with(&world, id, |c| c.is_moving()));
    assert!(chases(&game_tick(&world, T0 + 40)).is_empty());
    assert!(chases(&game_tick(&world, T0 + 80)).is_empty());

    world
        .instance
        .state_mut()
        .mobs_mut()
        .get_mut(&MOB_ID)
        .unwrap()
        .update_position(20, 12);
    world.instance.publish_view();
    let forwarded = game_tick(&world, T0 + 120);

    let replanned = chases(&forwarded);
    assert_eq!(replanned.len(), 1);
    assert!(matches!(
        replanned[0],
        MovementKind::Chase {
            target_x: 20,
            target_y: 12,
            ..
        }
    ));
}

#[test]
fn skill_chase_stops_at_skill_range() {
    let world = world(&[], Some((25, 10)));
    let id = add_char(&world, 10, 10);
    with(&world, id, |c| {
        c.status.known_skills.push(KnownSkill {
            value: SkillEnum::MgFirebolt,
            level: 1,
        })
    });
    let skill_range = skills::skill_enums::to_object(SkillEnum::from_id(19), 1).unwrap().range() as i32;
    world.ctx.server.add_to_next_tick(GameEvent::CharacterUseSkill(CharacterUseSkill {
        char_id: id,
        target_id: MOB_ID,
        skill_id: 19,
        skill_level: 1,
        requested_at: T0,
    }));

    let forwarded = game_tick(&world, T0);
    move_tick(&world, T0);

    assert!(matches!(
        chases(&forwarded).first(),
        Some(MovementKind::Chase { range, purpose: ChasePurpose::Skill, .. }) if *range == skill_range
    ));
    assert!(with(&world, id, |c| c.has_pending_skill()));
    let path: Vec<(u16, u16)> = with(&world, id, |c| {
        c.movements.iter().map(|m| (m.position().x, m.position().y)).collect()
    });
    let last = path[0];
    let before_last = path[1];
    assert!(in_attack_range(last.0 as i32, last.1 as i32, 25, 10, skill_range));
    assert!(!in_attack_range(
        before_last.0 as i32,
        before_last.1 as i32,
        25,
        10,
        skill_range
    ));
}

#[test]
fn arrival_does_not_change_action() {
    let world = world(&[], Some((60, 60)));
    let using_skill = add_char(&world, 10, 10);
    let idle = add_char_with_id(&world, CHAR_ID + 1, 10, 20);
    with(&world, using_skill, |c| {
        let skill = skills::skill_enums::to_object(SkillEnum::from_id(19), 1).unwrap();
        c.set_skill_in_use(Some(MOB_ID), T0, skill);
    });
    request_walk(&world, using_skill, T0, 13, 10);
    request_walk(&world, idle, T0, 13, 20);
    move_tick(&world, T0);

    assert!(with(&world, idle, |c| c.is_moving() && c.is_idle()));
    for i in 1..=40 {
        move_tick(&world, T0 + i * 20);
    }

    assert_eq!(position(&world, using_skill), (13, 10));
    assert_eq!(position(&world, idle), (13, 20));
    assert!(with(&world, using_skill, |c| matches!(
        c.action,
        CharacterAction::UsingSkill { .. }
    ) && c.skill_in_use.is_some()));
    assert!(with(&world, idle, |c| c.is_idle() && !c.is_moving()));
}

#[test]
fn catch_up_stops_at_warp() {
    let mut warp = Warp::new();
    warp.id = 777;
    warp.map_name = MAP.to_string();
    warp.name = "exit".to_string();
    warp.x = 13;
    warp.y = 10;
    warp.dest_map_name = "prt_fixture".to_string();
    warp.to_x = 5;
    warp.to_y = 5;
    let world = world_with_warps(&[], None, vec![warp]);
    let id = add_char(&world, 11, 10);
    with(&world, id, |c| {
        c.set_last_moved_at(T0);
        c.movements = vec![
            movement::Movement::new(14, 10, T0 + 450),
            movement::Movement::new(13, 10, T0 + 300),
            movement::Movement::new(12, 10, T0 + 150),
        ];
    });

    move_tick(&world, T0 + 320);

    assert_eq!(position(&world, id), (13, 10));
    assert!(with(&world, id, |c| !c.is_moving()));
    assert!(
        drain_server_events(&world)
            .iter()
            .any(|event| matches!(event, GameEvent::CharacterRemoveFromMap(_)))
    );
}

#[test]
fn walking_onto_warp_corner_cell_warps() {
    let mut warp = Warp::new();
    warp.id = 777;
    warp.map_name = MAP.to_string();
    warp.name = "exit".to_string();
    warp.x = 13;
    warp.y = 10;
    warp.x_size = 1;
    warp.y_size = 1;
    warp.dest_map_name = "prt_fixture".to_string();
    warp.to_x = 5;
    warp.to_y = 5;
    let world = world_with_warps(&[], None, vec![warp]);
    let id = add_char(&world, 16, 10);
    with(&world, id, |c| {
        c.set_last_moved_at(T0);
        c.movements = vec![
            movement::Movement::new(13, 10, T0 + 450),
            movement::Movement::new(14, 10, T0 + 300),
            movement::Movement::new(15, 10, T0 + 150),
        ];
    });

    move_tick(&world, T0 + 320);

    assert_eq!(position(&world, id), (14, 10));
    assert!(with(&world, id, |c| !c.is_moving()));
    assert!(
        drain_server_events(&world)
            .iter()
            .any(|event| matches!(event, GameEvent::CharacterRemoveFromMap(_)))
    );
}

#[test]
fn diagonal_delay_is_fourteen_tenths_of_speed() {
    assert_eq!(movement::Movement::delay(150, true), 210);
    assert_eq!(movement::Movement::delay(150, false), 150);
}

fn stand_entries_for(world: &World, viewer: u32, gid: u32) -> usize {
    sent_packets::<PacketZcNotifyStandEntry>(world, PacketZcNotifyStandEntry::PACKET_ID)
        .iter()
        .filter(|(delivery, entry)| *delivery == Delivery::Char(viewer) && entry.gid == gid)
        .count()
}

fn notify_moves_for(world: &World, viewer: u32, gid: u32) -> Vec<PacketZcNotifyMove> {
    sent_packets::<PacketZcNotifyMove>(world, PacketZcNotifyMove::PACKET_ID)
        .into_iter()
        .filter(|(delivery, packet)| *delivery == Delivery::Char(viewer) && packet.gid == gid)
        .map(|(_, packet)| packet)
        .collect()
}

fn run_until_in_view(world: &World, viewer: u32, target: u32, from: u128) -> u128 {
    for i in 1..600u128 {
        let tick = from + i * 20;
        if i % 2 == 0 {
            game_tick(world, tick);
        }
        move_tick(world, tick);
        if with(world, viewer, |c| c.is_map_item_in_fov(target)) {
            return tick;
        }
    }
    panic!("character {target} never entered the view of {viewer}");
}

#[test]
fn moving_character_entering_fov_sends_move() {
    let world = world(&[], None);
    let walker = add_viewer(&world, 150_001, 50, 30);
    let observer = add_viewer(&world, 150_002, 50, 68);
    request_walk(&world, walker, T0, 50, 50);
    move_tick(&world, T0);

    run_until_in_view(&world, observer, walker, T0);

    let walker_position = position(&world, walker);
    assert_eq!(stand_entries_for(&world, observer, walker), 1);
    let moves = notify_moves_for(&world, observer, walker);
    assert_eq!(moves.len(), 1);
    assert_eq!(moves[0].move_data, move_data(walker_position, (50, 50)));
}

#[test]
fn idle_character_entering_fov_sends_only_stand_entry() {
    let world = world(&[], None);
    let idle = add_viewer(&world, 150_001, 50, 48);
    let walker = add_viewer(&world, 150_002, 50, 69);
    request_walk(&world, walker, T0, 50, 60);
    move_tick(&world, T0);

    run_until_in_view(&world, walker, idle, T0);

    assert_eq!(stand_entries_for(&world, walker, idle), 1);
    assert!(notify_moves_for(&world, walker, idle).is_empty());
}

#[test]
fn move_start_time_is_send_tick() {
    let world = world(&[], None);
    let id = add_char(&world, 10, 10);
    start_walk(&world, id, T0 + 10, T0 + 20, (10, 20));
    request_walk(&world, id, T0 + 100, 20, 10);
    move_tick(&world, T0 + 120);

    let player_start_times: Vec<u32> = player_moves(&world).iter().map(|packet| packet.move_start_time).collect();
    let notify_start_times: Vec<u32> = sent_packets::<PacketZcNotifyMove>(&world, PacketZcNotifyMove::PACKET_ID)
        .iter()
        .map(|(_, packet)| packet.move_start_time)
        .collect();
    let expected = vec![(T0 + 20) as u32, (T0 + 120) as u32];
    assert_eq!(player_start_times, expected);
    assert_eq!(notify_start_times, expected);
}

#[test]
fn clear_fov_forces_recompute() {
    let world = world(&[], Some((52, 50)));
    let viewer = add_viewer(&world, 150_001, 50, 50);
    let neighbour = add_viewer(&world, 150_002, 55, 50);
    game_tick(&world, T0);
    assert_eq!(stand_entries_for(&world, viewer, neighbour), 1);
    assert_eq!(stand_entries_for(&world, viewer, MOB_ID), 1);
    game_tick(&world, T0 + 40);
    assert_eq!(stand_entries_for(&world, viewer, neighbour), 1);

    world.ctx.server.add_to_next_tick(GameEvent::CharacterClearFov(viewer));
    game_tick(&world, T0 + 80);

    assert_eq!(stand_entries_for(&world, viewer, neighbour), 2);
    assert_eq!(stand_entries_for(&world, viewer, MOB_ID), 2);
}

#[test]
fn warp_flag_without_warp_does_not_panic() {
    let world = world_with_warp_flag_only(&[(13, 10)]);
    let id = add_char(&world, 10, 10);
    start_walk(&world, id, T0, T0, (16, 10));

    for i in 1..200u128 {
        move_tick(&world, T0 + i * 20);
    }

    assert_eq!(position(&world, id), (16, 10));
}

const SPAM_INTERVAL: u128 = 40;

#[test]
fn one_shot_attack_spam_respects_aspd() {
    let world = world(&[], Some((11, 10)));
    let id = add_char(&world, 10, 10);

    for i in 0..25 {
        request_attack(&world, id, T0 + i * SPAM_INTERVAL, false);
        game_tick(&world, T0 + i * SPAM_INTERVAL);
    }

    assert_eq!(swings(&world, id), 1);
}

#[test]
fn mixed_attack_requests_respect_aspd() {
    let world = world(&[], Some((11, 10)));
    let id = add_char(&world, 10, 10);

    for i in 0..50 {
        request_attack(&world, id, T0 + i * SPAM_INTERVAL, i % 2 == 1);
        game_tick(&world, T0 + i * SPAM_INTERVAL);
    }

    let swings = swings(&world, id);
    assert!((1..=2).contains(&swings), "swings {swings}");
}

#[test]
fn request_act_with_unknown_action_is_dropped() {
    let world = world(&[], Some((11, 10)));
    let id = add_char(&world, 10, 10);
    let mut packet = PacketCzRequestAct::new();
    packet.set_target_gid(MOB_ID);
    packet.set_action(200);
    packet.fill_raw();

    handle_action(&world.ctx.server, request_for(id, &packet));

    assert!(drain_server_events(&world).is_empty());
}

fn use_skill_packet(skid: u16, selected_level: i16) -> PacketCzUseSkill {
    let mut packet = PacketCzUseSkill::new();
    packet.set_skid(skid);
    packet.set_selected_level(selected_level);
    packet.set_target_id(MOB_ID);
    packet.fill_raw();
    packet
}

#[test]
fn use_skill_packet_with_unknown_skid_or_bad_level_is_dropped() {
    let world = world(&[], Some((11, 10)));
    let id = add_char(&world, 10, 10);

    for (skid, level) in [(60000, 1), (19, -1), (19, 0), (19, 257)] {
        handle_use_skill(&world.ctx.server, request_for(id, &use_skill_packet(skid, level)));
        assert!(drain_server_events(&world).is_empty(), "skid {skid} level {level} was queued");
    }

    handle_use_skill(&world.ctx.server, request_for(id, &use_skill_packet(19, 10)));
    let queued = drain_server_events(&world);
    assert!(matches!(
        queued.as_slice(),
        [GameEvent::CharacterUseSkill(CharacterUseSkill {
            skill_id: 19,
            skill_level: 10,
            ..
        })]
    ));
}

fn ground_skill_packet(skid: u16, selected_level: i16, x: i16, y: i16) -> PacketCzUseSkillToGround {
    let mut packet = PacketCzUseSkillToGround::new();
    packet.set_skid(skid);
    packet.set_selected_level(selected_level);
    packet.set_x_pos(x);
    packet.set_y_pos(y);
    packet.fill_raw();
    packet
}

#[test]
fn ground_skill_packet_is_routed() {
    let world = world(&[], None);
    let id = add_char(&world, 10, 10);

    handle_use_skill_to_ground(&world.ctx.server, request_for(id, &ground_skill_packet(47, 3, 14, 11)));

    let queued = drain_server_events(&world);
    assert!(matches!(
        queued.as_slice(),
        [GameEvent::CharacterUseSkillToGround(CharacterUseSkillToGround {
            char_id,
            skill_id: 47,
            skill_level: 3,
            x: 14,
            y: 11,
            ..
        })] if *char_id == id
    ));
}

#[test]
fn ground_skill_packet_with_bad_fields_is_dropped() {
    let world = world(&[], None);
    let id = add_char(&world, 10, 10);

    for (skid, level, x, y) in [(47, 1, -1, 5), (47, 1, 5, -1), (47, 0, 5, 5), (47, 257, 5, 5), (60000, 1, 5, 5)] {
        handle_use_skill_to_ground(&world.ctx.server, request_for(id, &ground_skill_packet(skid, level, x, y)));
        assert!(
            drain_server_events(&world).is_empty(),
            "skid {skid} level {level} at ({x}, {y}) was queued"
        );
    }
}

fn archer_with_shower(world: &World, x: u16, y: u16) -> u32 {
    let id = add_char(world, x, y);
    with(world, id, |c| {
        c.status.hp = 100;
        c.status.sp = 1000;
        equip_item_from_name(c, "Arrow");
        equip_item_from_name(c, "Bow");
        c.status.known_skills.push(KnownSkill {
            value: SkillEnum::AcShower,
            level: 1,
        });
    });
    id
}

fn queue_ground_shower(world: &World, id: u32, requested_at: u128, (x, y): (u16, u16)) {
    world
        .ctx
        .server
        .add_to_next_tick(GameEvent::CharacterUseSkillToGround(CharacterUseSkillToGround {
            char_id: id,
            skill_id: SkillEnum::AcShower.id(),
            skill_level: 1,
            x,
            y,
            requested_at,
        }));
}

#[test]
fn ground_skill_out_of_range_walks_then_casts() {
    let world = world(&[], None);
    let id = archer_with_shower(&world, 10, 10);
    add_mob(&world, 90_010, 30, 10);
    let range = with(&world, id, |c| c.status.attack_range()) as i32;
    queue_ground_shower(&world, id, T0, (30, 10));

    let forwarded = game_tick(&world, T0);
    move_tick(&world, T0);

    assert!(matches!(
        chases(&forwarded).first(),
        Some(MovementKind::Chase { target_id: 0, target_x: 30, target_y: 10, range: chase_range, purpose: ChasePurpose::Skill })
            if *chase_range == range
    ));
    assert_eq!(with(&world, id, |c| c.pending_skill().ground), Some((30, 10)));
    assert_eq!(sp_of_char(&world, id), 1000);

    run_ticks(&world, T0 + 20, 150, 2);

    let acks = sent_packets::<PacketZcUseSkillAck>(&world, PacketZcUseSkillAck::PACKET_ID);
    assert_eq!(acks.len(), 1);
    assert_eq!((acks[0].1.x_pos, acks[0].1.y_pos), (30, 10));
    assert!(with(&world, id, |c| !c.has_pending_skill()));
    assert!(in_attack_range(
        position(&world, id).0 as i32,
        position(&world, id).1 as i32,
        30,
        10,
        range
    ));
}

#[test]
fn walk_cancels_pending_ground_skill() {
    let world = world(&[], None);
    let id = archer_with_shower(&world, 10, 10);
    queue_ground_shower(&world, id, T0, (30, 10));
    game_tick(&world, T0);
    move_tick(&world, T0);
    assert!(with(&world, id, |c| c.has_pending_skill()));

    request_walk(&world, id, T0 + 100, 10, 30);
    move_tick(&world, T0 + 120);

    assert!(with(&world, id, |c| !c.has_pending_skill()));
    run_ticks(&world, T0 + 140, 100, 2);
    assert!(sent_packets::<PacketZcUseSkillAck>(&world, PacketZcUseSkillAck::PACKET_ID).is_empty());
}

fn sp_of_char(world: &World, id: u32) -> u32 {
    with(world, id, |c| c.status.sp())
}

#[test]
fn upgrade_skill_packet_with_unknown_skid_is_dropped() {
    let world = world(&[], None);
    let id = add_char(&world, 10, 10);
    let upgrade_packet = |skid: u16| {
        let mut packet = PacketCzUpgradeSkillLevel::new();
        packet.set_skid(skid);
        packet.fill_raw();
        packet
    };

    handle_player_skill_allocation(&world.ctx.server, request_for(id, &upgrade_packet(60000)));
    assert!(drain_server_events(&world).is_empty());

    handle_player_skill_allocation(&world.ctx.server, request_for(id, &upgrade_packet(5)));
    assert!(matches!(
        drain_server_events(&world).as_slice(),
        [GameEvent::CharacterSkillUpgrade(_)]
    ));
}

#[test]
fn stat_change_packet_with_invalid_status_or_amount_is_dropped() {
    let world = world(&[], None);
    let id = add_char(&world, 10, 10);
    let status_change_packet = |status_id: u16, change_amount: u8| {
        let mut packet = PacketCzStatusChange::new();
        packet.set_status_id(status_id);
        packet.set_change_amount(change_amount);
        packet.fill_raw();
        packet
    };

    for (status_id, change_amount) in [(200, 1), (0, 1), (19, 1), (13, 0)] {
        handle_player_status_change(
            &world.ctx.server,
            request_for(id, &status_change_packet(status_id, change_amount)),
        );
        assert!(
            drain_server_events(&world).is_empty(),
            "status_id {status_id} change_amount {change_amount}"
        );
    }

    handle_player_status_change(&world.ctx.server, request_for(id, &status_change_packet(13, 1)));
    assert!(matches!(
        drain_server_events(&world).as_slice(),
        [GameEvent::CharacterUpdateStat(_)]
    ));
}
