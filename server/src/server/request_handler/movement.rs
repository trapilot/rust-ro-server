use std::time::{SystemTime, UNIX_EPOCH};

use movement::position::Position;
use packets::packets::{PacketCzJxMount, PacketCzJxPkMode, PacketCzPosture, PacketCzRequestMove};

use crate::server::model::events::game_event::GameEvent::CharacterMove;
use crate::server::model::events::game_event::{CharacterMovement, CharacterSetMount, CharacterSetPkMode, CharacterSetPosture, GameEvent};
use crate::server::model::move_mode::Posture;
use crate::server::model::movement::{Movable, Movement};
use crate::server::model::path::{get_cell_index_of, path_search_client_side_algorithm};
use crate::server::model::position::PositionPacket;
use crate::server::model::request::Request;
use crate::server::{STATE_QUERY_TIMEOUT, Server};

pub fn handle_char_move(server: &Server, context: Request) {
    let move_packet = cast!(context.packet(), PacketCzRequestMove);
    let destination = Position::from_move_packet(move_packet);
    debug!("Request move to {}", destination);
    let char_id = context.session().char_id();
    let Some((map_instance, current_position, is_moving, canmove_tick)) = server
        .query_state(STATE_QUERY_TIMEOUT, move |state| {
            let character = state.get_character(char_id)?;
            let map_instance = state.get_map_instance_from_character(character)?;
            let mut current_position = Position {
                x: character.x(),
                y: character.y(),
                dir: 0,
            };
            if let Some(previous_movement) = character.peek_movement() {
                current_position = *previous_movement.position();
            }
            Some((
                map_instance,
                current_position,
                character.is_moving(),
                character.get_canmove_tick(),
            ))
        })
        .flatten()
    else {
        warn!("Ignoring move request of unknown char {char_id}");
        return;
    };
    let path = path_search_client_side_algorithm(
        map_instance.x_size(),
        map_instance.y_size(),
        map_instance.cells(),
        current_position.x(),
        current_position.y(),
        destination.x,
        destination.y,
    );
    if path.is_empty() {
        let cells = map_instance.cells();
        let is_walkable = |x: u16, y: u16| {
            cells
                .get(get_cell_index_of(x, y, map_instance.x_size()))
                .is_some_and(|cell| cell & 1 == 1)
        };
        warn!(
            "No path for char {} on {} ({}x{}) from {},{} (walkable: {}) to {},{} (walkable: {}), moving: {}",
            char_id,
            map_instance.name(),
            map_instance.x_size(),
            map_instance.y_size(),
            current_position.x,
            current_position.y,
            is_walkable(current_position.x, current_position.y),
            destination.x,
            destination.y,
            is_walkable(destination.x, destination.y),
            is_moving
        );
    }
    let tick = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis();
    let start_at = if tick < canmove_tick {
        debug!("Character movement delayed until canmove_tick: {}ms", canmove_tick - tick);
        canmove_tick
    } else {
        tick
    };
    let path = Movement::from_path(path, start_at);
    // if let Some(previous_movement) = maybe_previous_movement {
    //     path.push(previous_movement);
    // }
    server.add_to_next_movement_tick(CharacterMove(CharacterMovement {
        char_id,
        destination,
        path,
        start_at,
        current_position,
        cancel_attack: true,
    }));
    // debug_in_game_chat(&session, format!("path: {:?}", path.iter().map(|node|
    // (node.x, node.y)).collect::<Vec<(u16, u16)>>()));
    // debug_in_game_chat(&session, format!("current_position: {:?}, destination
    // {:?}", current_position, destination));
}

pub fn handle_jx_pk_mode(server: &Server, context: Request) {
    let packet = cast!(context.packet(), PacketCzJxPkMode);
    server.add_to_next_tick(jx_pk_mode_event(context.session().char_id(), packet));
}

pub fn handle_jx_mount(server: &Server, context: Request) {
    let packet = cast!(context.packet(), PacketCzJxMount);
    server.add_to_next_tick(jx_mount_event(context.session().char_id(), packet));
}

pub fn jx_pk_mode_event(char_id: u32, packet: &PacketCzJxPkMode) -> GameEvent {
    GameEvent::CharacterSetPkMode(CharacterSetPkMode {
        char_id,
        on: packet.on != 0,
    })
}

pub fn jx_mount_event(char_id: u32, packet: &PacketCzJxMount) -> GameEvent {
    GameEvent::CharacterSetMount(CharacterSetMount {
        char_id,
        mount: packet.mount != 0,
    })
}

pub fn handle_posture(server: &Server, context: Request) {
    let packet = cast!(context.packet(), PacketCzPosture);
    if let Some(event) = posture_event(context.session().char_id(), packet) {
        server.add_to_next_tick(event);
    }
}

pub fn posture_event(char_id: u32, packet: &PacketCzPosture) -> Option<GameEvent> {
    let posture = [Posture::Standing, Posture::Meditating]
        .into_iter()
        .find(|posture| posture.value() == packet.posture)?;
    Some(GameEvent::CharacterSetPosture(CharacterSetPosture { char_id, posture }))
}
