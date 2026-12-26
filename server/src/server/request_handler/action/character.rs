use log::debug;
use models::enums::EnumWithNumberValue;
use models::enums::skill_enums::SkillEnum;
use models::enums::status::StatusTypes;
use packets::packets::{PacketCzStatusChange, PacketCzUpgradeSkillLevel};

use crate::server::Server;
use crate::server::model::events::game_event::{CharacterSkillUpgrade, CharacterUpdateStat, GameEvent};
use crate::server::model::request::Request;

pub fn handle_player_status_change(server: &Server, context: Request) {
    let packez_cz_status_change = cast!(context.packet(), PacketCzStatusChange);
    let is_base_stat = StatusTypes::try_from_value(packez_cz_status_change.status_id as usize)
        .map(|status_type| status_type.is_base_stat())
        .unwrap_or(false);
    if !is_base_stat || packez_cz_status_change.change_amount == 0 {
        debug!(
            "Dropped CZ_STATUS_CHANGE with status_id {} change_amount {}",
            packez_cz_status_change.status_id, packez_cz_status_change.change_amount
        );
        return;
    }
    server
        .tasks_queue
        .add_to_first_index(GameEvent::CharacterUpdateStat(CharacterUpdateStat {
            char_id: context.session().char_id.unwrap(),
            stat_id: packez_cz_status_change.status_id,
            change_amount: packez_cz_status_change.change_amount as u16,
        }));
}

pub fn handle_player_skill_allocation(server: &Server, context: Request) {
    let packez_cz_upgrade_skill = cast!(context.packet(), PacketCzUpgradeSkillLevel);
    if SkillEnum::try_from_value(packez_cz_upgrade_skill.skid as u32).is_err() {
        debug!("Dropped CZ_UPGRADE_SKILLLEVEL with skid {}", packez_cz_upgrade_skill.skid);
        return;
    }
    server
        .tasks_queue
        .add_to_first_index(GameEvent::CharacterSkillUpgrade(CharacterSkillUpgrade {
            char_id: context.session().char_id(),
            skill_id: packez_cz_upgrade_skill.skid,
        }));
}
