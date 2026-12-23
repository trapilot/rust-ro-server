use packets::packets::{Packet, PacketCzReqMobStatus};

use crate::server::Server;
use crate::server::model::request::Request;
use crate::server::service::global_config_service::GlobalConfigService;
use crate::server::service::map_instance_service::{clamp_mob_level, mob_status_packet};

pub fn handle_mob_status_request(server: &Server, context: Request) {
    let packet = cast!(context.packet(), PacketCzReqMobStatus);
    let character = server.state().get_character_from_context_unsafe(&context);
    let Some(map_instance) = server
        .state()
        .get_map_instance(character.current_map_name(), character.current_map_instance())
    else {
        return;
    };
    let map_instance_state = map_instance.state();
    let Some(mob) = map_instance_state.get_mob(packet.gid).filter(|mob| mob.is_present()) else {
        debug!("Mob status requested for unknown mob {}", packet.gid);
        return;
    };
    let configuration = GlobalConfigService::instance();
    let level = clamp_mob_level(configuration.get_mob(mob.mob_id as i32).level);
    let mut status = mob_status_packet(mob, level, configuration.packetver());
    socket_send!(context, status);
}
