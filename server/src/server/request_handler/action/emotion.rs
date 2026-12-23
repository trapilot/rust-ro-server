use packets::packets::PacketCzReqEmotion;

use crate::server::Server;
use crate::server::model::events::game_event::{CharacterEmotion, GameEvent};
use crate::server::model::request::Request;

pub fn handle_emotion(server: &Server, context: Request) {
    let packet = cast!(context.packet(), PacketCzReqEmotion);
    server.add_to_next_tick(emotion_event(context.session().char_id(), packet));
}

pub fn emotion_event(char_id: u32, packet: &PacketCzReqEmotion) -> GameEvent {
    GameEvent::CharacterEmotion(CharacterEmotion {
        char_id,
        emote_type: packet.atype,
    })
}

#[cfg(test)]
mod tests {
    use packets::packets::{Packet, PacketCzReqEmotion};

    use super::emotion_event;
    use crate::server::model::events::game_event::{CharacterEmotion, GameEvent};

    #[test]
    fn test_cz_req_emotion_queues_character_emotion() {
        let mut packet = PacketCzReqEmotion::new(20120307);
        packet.set_atype(5);
        packet.fill_raw();

        let event = emotion_event(150000, &packet);

        assert_eq!(
            event,
            GameEvent::CharacterEmotion(CharacterEmotion {
                char_id: 150000,
                emote_type: 5
            })
        );
    }
}
