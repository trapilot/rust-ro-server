use std::thread::sleep;
use std::time::Duration;

use models::enums::EnumWithMaskValueU16;
use models::enums::cell::CellType;
use movement::Movable;
use movement::position::Position;
use packets::packets::Packet;
use std::sync::Arc;

use crate::server::Server;
use crate::server::model::action::{Attack, Damage, PendingSkill};
use crate::server::model::events::client_notification::Notification;
use crate::server::model::events::game_event::{CharacterAttack, CharacterMovement, GameEvent, MovementKind};
use crate::server::model::events::map_event::MapEvent;
use crate::server::model::map::Map;
use crate::server::model::map_instance::MapInstance;
use crate::server::model::map_item::{MapItems, ToMapItem};
use crate::server::model::tasks_queue::TasksQueue;
use crate::server::model::warp::Warp;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::state::character::{Character, CharacterAction};
use crate::tests::common::character_helper::create_character;
use crate::tests::common::map_instance_helper::{create_named_map_instance_with_cells, create_named_map_instance_with_warps};
use crate::tests::common::mob_helper::create_mob_at_position;
use crate::tests::server_service_test::{ServerServiceTestContext, before_each};

pub(crate) const MAP: &str = "Prontera";
pub(crate) const MOB_ID: u32 = 90_001;
pub(crate) const CHAR_ID: u32 = 150_000;
pub(crate) const T0: u128 = 100_000;
pub(crate) const SIZE: usize = 100;

pub(crate) struct World {
    pub(crate) ctx: ServerServiceTestContext,
    pub(crate) instance: Arc<MapInstance>,
}

pub(crate) fn world(blocked: &[(u16, u16)], mob: Option<(u16, u16)>) -> World {
    world_with_warps(blocked, mob, vec![])
}

pub(crate) fn world_with_warps(blocked: &[(u16, u16)], mob: Option<(u16, u16)>, warps: Vec<Warp>) -> World {
    build_world(blocked, mob, warps, &[])
}

pub(crate) fn world_with_warp_flag_only(flagged: &[(u16, u16)]) -> World {
    build_world(&[], None, vec![], flagged)
}

fn build_world(blocked: &[(u16, u16)], mob: Option<(u16, u16)>, warps: Vec<Warp>, flagged: &[(u16, u16)]) -> World {
    let ctx = before_each();
    let mut cells = vec![CellType::Walkable.as_flag(); SIZE * SIZE + 1];
    for (x, y) in blocked {
        cells[*x as usize + *y as usize * SIZE] = 0;
    }
    for (x, y) in flagged {
        cells[*x as usize + *y as usize * SIZE] |= CellType::Warp.as_flag();
    }
    let mut map_warps = vec![];
    for warp in warps {
        let destination = create_named_map_instance_with_cells(
            &warp.dest_map_name,
            SIZE as u16,
            SIZE as u16,
            vec![CellType::Walkable.as_flag(); SIZE * SIZE + 1],
            ctx.client_notification_sender.clone(),
            Arc::new(TasksQueue::new()),
        );
        destination.publish_view();
        ctx.server
            .state_mut()
            .map_instances_mut()
            .entry(warp.dest_map_name.clone())
            .or_default()
            .push(Arc::new(destination));
        map_warps.push(warp);
    }
    Map::new(
        SIZE as u16,
        SIZE as u16,
        (SIZE * SIZE) as i32,
        MAP.to_string(),
        format!("{MAP}.gat"),
        map_warps.clone(),
        Default::default(),
        Default::default(),
    )
    .set_warp_cells(&mut cells, &mut MapItems::new(0));
    let instance = create_named_map_instance_with_warps(
        MAP,
        SIZE as u16,
        SIZE as u16,
        cells,
        map_warps,
        ctx.client_notification_sender.clone(),
        Arc::new(TasksQueue::new()),
    );
    if let Some((x, y)) = mob {
        instance.state_mut().insert_mob(create_mob_at_position(MOB_ID, "PORING", x, y));
    }
    instance.publish_view();
    let instance = Arc::new(instance);
    ctx.server
        .state_mut()
        .map_instances_mut()
        .entry(MAP.to_string())
        .or_default()
        .push(instance.clone());
    World { ctx, instance }
}

pub(crate) fn add_char(world: &World, x: u16, y: u16) -> u32 {
    add_char_with_id(world, CHAR_ID, x, y)
}

pub(crate) fn add_char_with_id(world: &World, char_id: u32, x: u16, y: u16) -> u32 {
    let mut character: Character = create_character();
    character.char_id = char_id;
    character.x = x;
    character.y = y;
    character.status.set_hp(100);
    world
        .ctx
        .server
        .state_mut()
        .insert_character(character)
        .unwrap_or_else(|_| panic!("character inserted"));
    char_id
}

pub(crate) fn add_viewer(world: &World, char_id: u32, x: u16, y: u16) -> u32 {
    add_char_with_id(world, char_id, x, y);
    let item = with(world, char_id, |c| {
        c.loaded_from_client_side = true;
        c.to_map_item()
    });
    world.instance.state_mut().insert_item(item);
    world.instance.publish_view();
    char_id
}

pub(crate) fn with<R>(world: &World, char_id: u32, f: impl FnOnce(&mut Character) -> R) -> R {
    let mut state = world.ctx.server.state_mut();
    f(state.characters_mut().get_mut(&char_id).unwrap())
}

pub(crate) fn position(world: &World, char_id: u32) -> (u16, u16) {
    with(world, char_id, |c| (c.x(), c.y()))
}

pub(crate) fn walk_event(char_id: u32, requested_at: u128, x: u16, y: u16) -> GameEvent {
    GameEvent::CharacterMove(CharacterMovement {
        char_id,
        requested_at,
        kind: MovementKind::Walk {
            destination: Position { x, y, dir: 0 },
        },
    })
}

pub(crate) fn request_walk(world: &World, char_id: u32, requested_at: u128, x: u16, y: u16) {
    world.ctx.server.add_to_next_movement_tick(walk_event(char_id, requested_at, x, y));
}

pub(crate) fn request_attack(world: &World, char_id: u32, requested_at: u128, repeat: bool) {
    world.ctx.server.add_to_next_tick(GameEvent::CharacterAttack(CharacterAttack {
        char_id,
        target_id: MOB_ID,
        repeat,
        requested_at,
    }));
}

pub(crate) fn give_attack(world: &World, char_id: u32, requested_at: u128) {
    with(world, char_id, |c| {
        c.attack = Some(Attack {
            target: MOB_ID,
            repeat: true,
            last_attack_tick: 0,
            last_attack_motion: 0,
            requested_at,
            chase_goal: None,
        });
        c.action = CharacterAction::Attacking {
            target_id: MOB_ID,
            repeat: true,
        };
    });
}

pub(crate) fn add_mob(world: &World, id: u32, x: u16, y: u16) {
    add_mob_named(world, id, "PORING", x, y);
}

pub(crate) fn add_mob_named(world: &World, id: u32, name: &str, x: u16, y: u16) {
    world.instance.state_mut().insert_mob(create_mob_at_position(id, name, x, y));
    world.instance.publish_view();
    rebuild_fov_grid(world);
}

pub(crate) fn rebuild_fov_grid(world: &World) {
    let mut state = world.ctx.server.state_mut();
    let generation = state.advance_fov_generation();
    let view = world.instance.view();
    let cell = GlobalConfigService::instance().config().game.player_fov.max(1);
    state.rebuild_fov_grid(&world.instance, &view, cell, generation);
}

pub(crate) fn mob_damages(world: &World) -> Vec<Damage> {
    let mut damages = vec![];
    while let Some(events) = world.instance.pop_task() {
        damages.extend(events.into_iter().filter_map(|event| match event {
            MapEvent::MobDamage(damage) => Some(damage),
            _ => None,
        }));
    }
    damages
}

pub(crate) fn give_pending_skill(world: &World, char_id: u32, requested_at: u128) {
    with(world, char_id, |c| {
        c.pending_skill = Some(PendingSkill {
            target_id: MOB_ID,
            ground: None,
            skill_id: 19,
            skill_level: 1,
            requested_at,
        });
    });
}

pub(crate) fn forward_movement_events(world: &World) -> Vec<GameEvent> {
    let mut events = vec![];
    while let Some(tick_events) = world.ctx.movement_task_queue.pop() {
        events.extend(tick_events);
    }
    for event in events.iter() {
        world.ctx.server.add_to_next_movement_tick(event.clone());
    }
    events
}

pub(crate) fn game_tick(world: &World, tick: u128) -> Vec<GameEvent> {
    Server::game_loop_iteration(&world.ctx.server, tick);
    forward_movement_events(world)
}

pub(crate) fn move_tick(world: &World, tick: u128) {
    Server::movement_loop_iteration(
        &world.ctx.server,
        tick,
        &world.ctx.test_context.client_notification_sender(),
        &world.ctx.test_context.persistence_event_sender(),
    );
}

pub(crate) fn drain_server_events(world: &World) -> Vec<GameEvent> {
    let mut events = vec![];
    while let Some(tick_events) = world.ctx.server_task_queue.pop() {
        events.extend(tick_events);
    }
    events
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Delivery {
    Char(u32),
    Area,
}

pub(crate) fn split_packets(notification: &Notification) -> Vec<Box<dyn Packet>> {
    let bytes: Vec<u8> = match notification {
        Notification::Char(n) => n.serialized_packet().clone(),
        Notification::Area(n) => n.serialized_packet().clone(),
    };
    let mut packets = vec![];
    let mut rest = &bytes[..];
    while let Ok(packet) = packets::packets_parser::parse_server_packet(rest) {
        let len = packet.raw().len();
        if len == 0 {
            break;
        }
        rest = &rest[len..];
        packets.push(packet);
    }
    packets
}

pub(crate) fn sent_packets<T: Clone + 'static>(world: &World, packet_id: u16) -> Vec<(Delivery, T)> {
    sleep(Duration::from_millis(60));
    let notifications = world.ctx.test_context.received_notification();
    let guard = notifications.lock().unwrap();
    guard
        .iter()
        .flat_map(|notification| {
            let delivery = match notification {
                Notification::Char(n) => Delivery::Char(n.char_id()),
                Notification::Area(_) => Delivery::Area,
            };
            split_packets(notification)
                .into_iter()
                .filter(|packet| packet.id() == packet_id)
                .filter_map(|packet| packet.as_any().downcast_ref::<T>().cloned())
                .map(|packet| (delivery, packet))
                .collect::<Vec<_>>()
        })
        .collect()
}

pub(crate) fn player_moves(world: &World) -> Vec<packets::packets::PacketZcNotifyPlayerMove> {
    sent_packets::<packets::packets::PacketZcNotifyPlayerMove>(world, packets::packets::PacketZcNotifyPlayerMove::PACKET_ID)
        .into_iter()
        .map(|(_, packet)| packet)
        .collect()
}

pub(crate) fn clear_packets(world: &World) {
    sleep(Duration::from_millis(60));
    world.ctx.test_context.clear_sent_packet();
}

pub(crate) fn move_data(from: (u16, u16), to: (u16, u16)) -> [u8; 6] {
    Position {
        x: from.0,
        y: from.1,
        dir: 0,
    }
    .to_move_data(&Position { x: to.0, y: to.1, dir: 0 })
}

pub(crate) fn next_step(world: &World, char_id: u32) -> Option<(u16, u16, u128)> {
    with(world, char_id, |c| {
        c.peek_movement()
            .map(|movement| (movement.position().x, movement.position().y, movement.move_at()))
    })
}
