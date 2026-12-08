use packets::packets::{PacketCzMentorship, PacketCzMentorshipReply};

use crate::server::Server;
use crate::server::model::events::game_event::{CharacterMentorshipReply, CharacterMentorshipRequest, GameEvent};
use crate::server::model::mentorship::MentorshipAction;
use crate::server::model::request::Request;

pub fn mentorship_event(char_id: u32, packet: &PacketCzMentorship) -> Option<GameEvent> {
    let action = MentorshipAction::from_u8(packet.action)?;
    Some(GameEvent::CharacterMentorshipRequest(CharacterMentorshipRequest {
        char_id,
        action,
        target_id: packet.target_id,
    }))
}

pub fn mentorship_reply_event(char_id: u32, packet: &PacketCzMentorshipReply) -> Option<GameEvent> {
    let action = MentorshipAction::from_u8(packet.action).filter(|action| action.needs_consent())?;
    Some(GameEvent::CharacterMentorshipReply(CharacterMentorshipReply {
        char_id,
        action,
        inviter_id: packet.inviter_id,
        accept: packet.accept == 1,
    }))
}

pub fn handle_mentorship(server: &Server, context: Request) {
    let packet = cast!(context.packet(), PacketCzMentorship);
    if let Some(event) = mentorship_event(context.session().char_id(), packet) {
        server.add_to_next_tick(event);
    }
}

pub fn handle_mentorship_reply(server: &Server, context: Request) {
    let packet = cast!(context.packet(), PacketCzMentorshipReply);
    if let Some(event) = mentorship_reply_event(context.session().char_id(), packet) {
        server.add_to_next_tick(event);
    }
}
