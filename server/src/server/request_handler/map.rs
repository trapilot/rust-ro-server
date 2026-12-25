use models::enums::EnumWithMaskValueU64;
use models::enums::map::MapPropertyFlags;
use packets::packets::{Packet, PacketCzReqName, PacketZcAckReqNameAll, PacketZcHatEffect, PacketZcNotifyMapProperty};

use crate::server::Server;
use crate::server::model::events::game_event::GameEvent;
use crate::server::model::request::Request;
use crate::util::packet::chain_packets;
use crate::util::string::StringUtil;

pub fn handle_map_item_name(server: &Server, context: Request) {
    let gid = if context.packet().as_any().downcast_ref::<PacketCzReqName>().is_some() {
        let packet_cz_req_name = cast!(context.packet(), PacketCzReqName);
        packet_cz_req_name.aid
    } else {
        0
    };
    let Some(char_id) = context.session().char_id else {
        error!("Map item name requested by a session without character");
        return;
    };
    let item_name = server
        .on_game_thread(move |_, state| {
            let character = state.get_character(char_id)?;
            let map_item = state.map_item(gid, character.current_map_name(), character.current_map_instance())?;
            #[cfg(feature = "debug_mob_movement")]
            {
                Some(map_item.id().to_string())
            }
            #[cfg(not(feature = "debug_mob_movement"))]
            {
                Some(
                    state
                        .map_item_name(&map_item, character.current_map_name(), character.current_map_instance())
                        .unwrap_or_else(|| "unknown".to_string()),
                )
            }
        })
        .flatten();
    let Some(item_name) = item_name else {
        error!("Can't find map item with id: {}", gid);
        return;
    };
    let mut packet_zc_ack_reqnameall = PacketZcAckReqNameAll::new();
    packet_zc_ack_reqnameall.set_aid(gid);
    let mut name: [char; 24] = [0 as char; 24];
    item_name.fill_char_array(name.as_mut());
    packet_zc_ack_reqnameall.set_cname(name);
    // TODO handle guild name, guild title
    packet_zc_ack_reqnameall.fill_raw();
    socket_send!(context, packet_zc_ack_reqnameall);
}

pub fn handle_char_loaded_client_side(server: &Server, context: Request) {
    info!("Reload char");
    let session = context.session();
    let session_id = session.account_id;

    let mut packet_zc_notify_mapproperty2 = PacketZcNotifyMapProperty::new();
    let mut packet_zc_hat_effect = PacketZcHatEffect::new();
    packet_zc_notify_mapproperty2.set_atype(0x2); // TODO set this correctly see enum_macro map_type in hercules

    packet_zc_notify_mapproperty2.set_flags(MapPropertyFlags::IsUseCart.as_flag() as u32);
    packet_zc_notify_mapproperty2.fill_raw();
    packet_zc_hat_effect.set_aid(session_id);
    packet_zc_hat_effect.set_status(1);
    packet_zc_hat_effect.set_len(9); // len is: 9 (packet len) + number of effects
    packet_zc_hat_effect.fill_raw();
    let final_response_packet: Vec<u8> = chain_packets(vec![&packet_zc_hat_effect, &packet_zc_notify_mapproperty2]);
    socket_send_raw!(context, final_response_packet);
    server.add_to_tick(GameEvent::CharacterLoadedFromClientSide(session.char_id.unwrap()), 2);
}
