use packets::packets::PacketCzReqMobStatus;

use crate::server::Server;
use crate::server::model::events::map_event::{MapEvent, MobStatusRequest};
use crate::server::model::request::Request;
use crate::server::state::character::Character;
use crate::server::state::server::ServerState;

pub fn handle_mob_status_request(server: &Server, context: Request) {
    let packet = cast!(context.packet(), PacketCzReqMobStatus);
    let Some(char_id) = context.session().char_id else {
        return;
    };
    let mob_id = packet.gid;
    server.on_game_thread(move |_, state| match state.get_character(char_id) {
        Some(character) => enqueue_mob_status_request(state, character, mob_id),
        None => warn!("Mob status requested by char {char_id} who is not in game"),
    });
}

pub(crate) fn enqueue_mob_status_request(server_state: &ServerState, character: &Character, mob_id: u32) {
    let Some(map_instance) = server_state.get_map_instance(character.current_map_name(), character.current_map_instance()) else {
        return;
    };
    map_instance.add_to_next_tick(MapEvent::MobStatusRequest(MobStatusRequest {
        char_id: character.char_id,
        mob_id,
    }));
}
