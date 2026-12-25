use packets::packets::PacketCzPlayerChat;

use crate::server::Server;
use crate::server::model::request::Request;
use crate::server::request_handler::atcommand::handle_atcommand;
use crate::util::tick::get_tick;

pub(crate) fn is_atcommand(msg: &str, char_name: &str, symbol: char) -> bool {
    msg.starts_with(&format!("{char_name} : {symbol}"))
}

pub(crate) const CHAT_TEXT_MAX_BYTES: usize = 255;

pub(crate) fn validate_public_chat(msg: &str, char_name: &str) -> Option<String> {
    let msg = msg.trim_end_matches('\0');
    let text = msg.strip_prefix(char_name)?.strip_prefix(" : ")?;
    if text.trim().is_empty() || text.len() > CHAT_TEXT_MAX_BYTES || text.chars().any(char::is_control) {
        return None;
    }
    Some(format!("{char_name} : {text}"))
}

pub fn handle_chat(server: &Server, context: Request) {
    let packet_player_chat = cast!(context.packet(), PacketCzPlayerChat);
    let char_id = context.session().char_id();
    let msg = packet_player_chat.msg.clone();
    let symbol = server.configuration.game.atcommand_symbol;
    let Some(is_atcommand) = server
        .on_game_thread(move |server, state| {
            let character = state.characters_mut().get_mut(&char_id)?;
            if is_atcommand(&msg, &character.name, symbol) {
                return Some(true);
            }
            let Some(line) = validate_public_chat(&msg, &character.name) else {
                debug!("Dropped invalid public chat from char {char_id}");
                return Some(false);
            };
            if !character.chat_flood.allow(get_tick()) {
                debug!("Dropped flooding public chat from char {char_id}");
                return Some(false);
            }
            server.character_service().send_public_chat(character, &line);
            Some(false)
        })
        .flatten()
    else {
        warn!("Chat received from char {char_id} who is not in game");
        return;
    };
    if is_atcommand {
        handle_atcommand(server, context, packet_player_chat);
    }
}

#[cfg(test)]
mod tests {
    use super::{CHAT_TEXT_MAX_BYTES, is_atcommand, validate_public_chat};

    #[test]
    fn public_chat_rejects_foreign_name_prefix() {
        assert_eq!(validate_public_chat("Admin : hi", "A"), None);
        assert_eq!(validate_public_chat("A: hi", "A"), None);
        assert_eq!(validate_public_chat("a : hi", "A"), None);
        assert_eq!(validate_public_chat("hi", "A"), None);
    }

    #[test]
    fn public_chat_rejects_empty_and_control_chars() {
        assert_eq!(validate_public_chat("A : ", "A"), None);
        assert_eq!(validate_public_chat("A :    ", "A"), None);
        assert_eq!(validate_public_chat("A : hi\0\0", "A"), Some("A : hi".to_string()));
        assert_eq!(validate_public_chat("A : h\0i", "A"), None);
        assert_eq!(validate_public_chat("A : h\ni", "A"), None);
    }

    #[test]
    fn public_chat_caps_text_at_255_bytes() {
        let at_limit = "x".repeat(CHAT_TEXT_MAX_BYTES);
        assert_eq!(
            validate_public_chat(&format!("A : {at_limit}"), "A"),
            Some(format!("A : {at_limit}"))
        );
        let over_limit = "x".repeat(CHAT_TEXT_MAX_BYTES + 1);
        assert_eq!(validate_public_chat(&format!("A : {over_limit}"), "A"), None);
        let multibyte = "ệ".repeat(86);
        assert_eq!(multibyte.len(), 258);
        assert_eq!(validate_public_chat(&format!("A : {multibyte}"), "A"), None);
    }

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
