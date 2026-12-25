use packets::packets::PacketCzPlayerChat;

use crate::server::Server;
use crate::server::model::request::Request;
use crate::server::request_handler::atcommand::handle_atcommand;

pub(crate) fn is_atcommand(msg: &str, char_name: &str, symbol: char) -> bool {
    msg.starts_with(&format!("{char_name} : {symbol}"))
}

pub fn handle_chat(server: &Server, context: Request) {
    let packet_player_chat = cast!(context.packet(), PacketCzPlayerChat);
    let char_id = context.session().char_id();
    let Some(char_name) = server
        .on_game_thread(move |_, state| state.get_character(char_id).map(|character| character.name.clone()))
        .flatten()
    else {
        warn!("Chat received from char {char_id} who is not in game");
        return;
    };
    debug!("Received chat from {}: {:?}", char_name, packet_player_chat.msg);
    if is_atcommand(&packet_player_chat.msg, &char_name, server.configuration.game.atcommand_symbol) {
        handle_atcommand(server, context, packet_player_chat);
    }
}

#[cfg(test)]
mod tests {
    use super::is_atcommand;

    #[test]
    fn is_atcommand_matches_configured_symbol() {
        assert!(is_atcommand("Bob : @go 1", "Bob", '@'));
    }

    #[test]
    fn is_atcommand_respects_custom_symbol() {
        assert!(!is_atcommand("Bob : @go", "Bob", '!'));
        assert!(is_atcommand("Bob : !go", "Bob", '!'));
    }

    #[test]
    fn is_atcommand_rejects_other_name_prefix() {
        assert!(!is_atcommand("Alice : @go", "Bob", '@'));
    }
}
