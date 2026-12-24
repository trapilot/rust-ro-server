use std::time::{SystemTime, UNIX_EPOCH};

use movement::position::Position;
use packets::packets::{PacketCzRequestMove, PacketCzRequestMove2};

use crate::server::model::events::game_event::CharacterMovement;
use crate::server::model::events::game_event::GameEvent::CharacterMove;
use crate::server::model::map::Map;
use crate::server::model::movement::{Movable, Movement};
use crate::server::model::path::path_search_client_side_algorithm;
use crate::server::model::position::PositionPacket;
use crate::server::model::request::Request;
use crate::server::Server;

pub fn handle_char_move(server: &Server, context: Request) {
    let destination = if context.packet().as_any().downcast_ref::<PacketCzRequestMove2>().is_some() {
        let move_packet = cast!(context.packet(), PacketCzRequestMove2);
        Position::from_move2_packet(move_packet)
    } else {
        let move_packet = cast!(context.packet(), PacketCzRequestMove);
        Position::from_move_packet(move_packet)
    };
    debug!("Request move to {}", destination);
    let tick = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis();
    let character = server.state().get_character_from_context_unsafe(&context);
    character.timing.set_last_move_request_tick(tick);
    let map_instance = server
        .state()
        .get_map_instance_from_character(character)
        .unwrap_or_else(|| panic!("Expected to find map instance for character but didn't succeed"));
    // server.add_to_next_movement_tick(CharacterClearMove(character.char_id));
    let mut current_position = Position {
        x: character.x(),
        y: character.y(),
        dir: 0,
    };
    if character.is_moving() {
        if let Some(previous_movement) = character.peek_movement() {
            // if get_current_time() > previous_movement.move_at() && ((get_current_time() -
            // previous_movement.move_at()) < (character.status.speed/2) as u128) {
            current_position = *previous_movement.position()
            // }
        }
    }
    // let maybe_previous_movement = character.peek_movement().cloned();

    let path = path_search_client_side_algorithm(
        map_instance.x_size(),
        map_instance.y_size(),
        map_instance.state().cells().as_ref(),
        current_position.x(),
        current_position.y(),
        destination.x,
        destination.y,
    );
    if path.is_empty() && (current_position.x, current_position.y) != (destination.x, destination.y) {
        let map_state = map_instance.state();
        let cells = map_state.cells();
        let (x_size, y_size) = (map_instance.x_size(), map_instance.y_size());
        warn!(
            "Empty path for char {} on {}: from {},{} (walkable: {}) to {},{} (walkable: {})",
            character.char_id,
            character.current_map_name(),
            current_position.x,
            current_position.y,
            Map::is_walkable_cell(cells, x_size, y_size, current_position.x, current_position.y),
            destination.x,
            destination.y,
            Map::is_walkable_cell(cells, x_size, y_size, destination.x, destination.y),
        );
    }
    let canmove_tick = character.get_canmove_tick();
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
        char_id: character.char_id,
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
