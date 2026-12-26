use log::debug;
use models::enums::skill_enums::SkillEnum;
use packets::packets::{PacketCzUseSkill, PacketCzUseSkillToGround};

use crate::Server;
use crate::server::model::events::game_event::{CharacterUseSkill, CharacterUseSkillToGround, GameEvent};
use crate::server::model::request::Request;
use crate::util::tick::get_tick;

pub fn handle_use_skill(server: &Server, context: Request) {
    let packet_cz_use_skill = cast!(context.packet(), PacketCzUseSkill);
    let Ok(skill_level) = u8::try_from(packet_cz_use_skill.selected_level) else {
        debug!("Dropped CZ_USE_SKILL with level {}", packet_cz_use_skill.selected_level);
        return;
    };
    if skill_level == 0 || SkillEnum::try_from_value(packet_cz_use_skill.skid as u32).is_err() {
        debug!(
            "Dropped CZ_USE_SKILL with skid {} level {}",
            packet_cz_use_skill.skid, skill_level
        );
        return;
    }

    server.add_to_next_tick(GameEvent::CharacterUseSkill(CharacterUseSkill {
        char_id: context.session().char_id(),
        target_id: packet_cz_use_skill.target_id,
        skill_id: packet_cz_use_skill.skid as u32,
        skill_level,
        requested_at: get_tick(),
    }));
}

pub fn handle_use_skill_to_ground(server: &Server, context: Request) {
    let packet = cast!(context.packet(), PacketCzUseSkillToGround);
    let (Ok(skill_level), Ok(x), Ok(y)) = (
        u8::try_from(packet.selected_level),
        u16::try_from(packet.x_pos),
        u16::try_from(packet.y_pos),
    ) else {
        debug!(
            "Dropped CZ_USE_SKILL_TO_GROUND with level {} at ({}, {})",
            packet.selected_level, packet.x_pos, packet.y_pos
        );
        return;
    };
    if skill_level == 0 || SkillEnum::try_from_value(packet.skid as u32).is_err() {
        debug!("Dropped CZ_USE_SKILL_TO_GROUND with skid {} level {}", packet.skid, skill_level);
        return;
    }

    server.add_to_next_tick(GameEvent::CharacterUseSkillToGround(CharacterUseSkillToGround {
        char_id: context.session().char_id(),
        skill_id: packet.skid as u32,
        skill_level,
        x,
        y,
        requested_at: get_tick(),
    }));
}
