use std::time::{SystemTime, UNIX_EPOCH};

use movement::position::Position;
use packets::packets::PacketCzRequestMove;

use crate::server::Server;
use crate::server::model::events::game_event::GameEvent::CharacterMove;
use crate::server::model::events::game_event::{CharacterMovement, MovementKind};
use crate::server::model::map::Map;
use crate::server::model::position::PositionPacket;
use crate::server::model::request::Request;

pub fn handle_char_move(server: &Server, context: Request) {
    let move_packet = cast!(context.packet(), PacketCzRequestMove);
    let destination = Position::from_move_packet(move_packet);
    debug!("Request move to {}", destination);
    let tick = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis();
    let Some(char_id) = context.session().char_id else {
        return;
    };
    server.on_game_thread(move |server, state| {
        let character = state.get_character(char_id)?;
        let Some(map_instance) = state.get_map_instance_from_character(character) else {
            error!("Move request from character {} who is not on a map instance", char_id);
            return None;
        };
        if !Map::is_walkable_cell(
            map_instance.cells(),
            map_instance.x_size(),
            map_instance.y_size(),
            destination.x,
            destination.y,
        ) {
            debug!("Dropping move request to non walkable cell {}", destination);
            return None;
        }
        character.timing.set_last_move_request_tick(tick);
        server.add_to_next_movement_tick(CharacterMove(CharacterMovement {
            char_id,
            requested_at: tick,
            kind: MovementKind::Walk { destination },
        }));
        Some(())
    });
}
