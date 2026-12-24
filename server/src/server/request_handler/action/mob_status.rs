use packets::packets::PacketCzReqMobStatus;

use crate::server::Server;
use crate::server::model::request::Request;
use crate::server::state::character::Character;
use crate::server::state::server::ServerState;

pub fn handle_mob_status_request(server: &Server, context: Request) {
    let packet = cast!(context.packet(), PacketCzReqMobStatus);
    let character = server.state().get_character_from_context_unsafe(&context);
    enqueue_mob_status_request(server.state(), character, packet.gid);
}

pub(crate) fn enqueue_mob_status_request(_server_state: &ServerState, _character: &Character, _mob_id: u32) {
    todo!("enqueue_mob_status_request")
}
