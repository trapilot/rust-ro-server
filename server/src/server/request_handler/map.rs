use models::enums::EnumWithMaskValueU64;
use models::enums::map::MapPropertyFlags;
use packets::packets::{Packet, PacketCzReqName, PacketZcHatEffect};

use crate::server::model::events::game_event::GameEvent;
use crate::server::model::request::Request;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::{STATE_QUERY_TIMEOUT, Server};
use crate::util::packet::{MAP_PROPERTY_NOTHING, build_ack_req_name_all, build_notify_map_property, chain_packets_raws_by_value};
use crate::util::string::StringUtil;

// The client keys its own entity by account id, while map items are keyed by
// char id. Only the session's own account id is translated: map item ids can
// overlap other account ids.
pub fn name_request_lookup_id(requested_id: u32, session_account_id: u32, session_char_id: u32) -> u32 {
    if requested_id == session_account_id {
        session_char_id
    } else {
        requested_id
    }
}

pub fn handle_map_item_name(server: &Server, context: Request) {
    let gid = if context.packet().as_any().downcast_ref::<PacketCzReqName>().is_some() {
        let packet_cz_req_name = cast!(context.packet(), PacketCzReqName);
        packet_cz_req_name.aid
    } else {
        0
    };
    let account_id = context.session().account_id;
    let session_char_id = context.session().char_id();
    let Some(Some((map_item_id, map_item_name))) = server.query_state(STATE_QUERY_TIMEOUT, move |state| {
        let character = state.get_character(session_char_id)?;
        let lookup_id = name_request_lookup_id(gid, account_id, character.char_id);
        let map_item = state.map_item(lookup_id, character.current_map_name(), character.current_map_instance())?;
        let name = state
            .map_item_name(&map_item, character.current_map_name(), character.current_map_instance())
            .unwrap_or_else(|| "unknown".to_string());
        Some((map_item.id(), name))
    }) else {
        debug!("Can't find map item with id: {}", gid);
        return;
    };
    let mut name: [char; 24] = [0 as char; 24];
    #[cfg(feature = "debug_mob_movement")]
    {
        map_item_id.to_string().fill_char_array(name.as_mut());
    }
    #[cfg(not(feature = "debug_mob_movement"))]
    {
        let _ = map_item_id;
        map_item_name.fill_char_array(name.as_mut());
    }
    // TODO handle guild name, guild title
    socket_send_raw!(
        context,
        build_ack_req_name_all(GlobalConfigService::instance().packetver(), gid, name)
    );
}

pub fn handle_char_loaded_client_side(server: &Server, context: Request) {
    info!("Reload char");
    let session = context.session();
    let session_id = session.account_id;

    let packetver = GlobalConfigService::instance().packetver();
    // TODO send pvp/woe property once maps carry those flags
    let map_property = build_notify_map_property(packetver, MAP_PROPERTY_NOTHING, MapPropertyFlags::IsUseCart.as_flag() as u32);
    let mut packet_zc_hat_effect = PacketZcHatEffect::new(packetver);
    packet_zc_hat_effect.set_aid(session_id);
    packet_zc_hat_effect.set_status(1);
    packet_zc_hat_effect.set_len(9); // len is: 9 (packet len) + number of effects
    packet_zc_hat_effect.fill_raw();
    let final_response_packet: Vec<u8> = chain_packets_raws_by_value(vec![packet_zc_hat_effect.raw, map_property]);
    socket_send_raw!(context, final_response_packet);
    server.add_to_tick(GameEvent::CharacterLoadedFromClientSide(session.char_id.unwrap()), 2);
}
