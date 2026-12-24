use packets::packets::PacketCzReqMobStatus;

use crate::server::Server;
use crate::server::model::events::map_event::{MapEvent, MobStatusRequest};
use crate::server::model::request::Request;
use crate::server::state::character::Character;
use crate::server::state::server::ServerState;

pub fn handle_mob_status_request(server: &Server, context: Request) {
    let packet = cast!(context.packet(), PacketCzReqMobStatus);
    let character = server.state().get_character_from_context_unsafe(&context);
    enqueue_mob_status_request(server.state(), character, packet.gid);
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
