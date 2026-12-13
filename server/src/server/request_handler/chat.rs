use packets::packets::PacketCzPlayerChat;

use crate::server::Server;
use crate::server::model::request::Request;
use crate::server::request_handler::atcommand::{can_use_atcommand, handle_atcommand};

pub fn handle_chat(server: &Server, context: Request) {
    let packet_player_chat = cast!(context.packet(), PacketCzPlayerChat);
    let char_id = context.session().char_id();
    let Some(name) = server.character_directory().get(char_id).map(|view| view.name.clone()) else {
        return;
    };
    debug!("Received chat from {}: {:?}", name, packet_player_chat.msg);
    if packet_player_chat.msg.starts_with(format!("{name} : @").as_str()) {
        if !can_use_atcommand(context.session().group_id, server.configuration.server.gm_min_group_id) {
            debug!("Denied atcommand from {}: insufficient group", name);
            return;
        }
        // TODO make symbol configurable
        handle_atcommand(server, context, packet_player_chat);
    }
}
