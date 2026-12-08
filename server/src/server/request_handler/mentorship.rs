use packets::packets::{PacketCzMentorship, PacketCzMentorshipReply};

use crate::server::model::events::game_event::GameEvent;

pub fn mentorship_event(_char_id: u32, _packet: &PacketCzMentorship) -> Option<GameEvent> {
    todo!("mentorship_event")
}

pub fn mentorship_reply_event(_char_id: u32, _packet: &PacketCzMentorshipReply) -> Option<GameEvent> {
    todo!("mentorship_reply_event")
}
