use packets::packets::PacketCzCameraViewSave;

use crate::server::Server;
use crate::server::model::camera_view::CameraView;
use crate::server::model::events::game_event::GameEvent;
use crate::server::model::request::Request;

pub fn handle_camera_view_save(server: &Server, context: Request) {
    let packet = cast!(context.packet(), PacketCzCameraViewSave);
    if let Some(event) = camera_view_update_event(context.session().char_id, packet) {
        server.add_to_next_tick(event);
    }
}

fn camera_view_update_event(char_id: Option<u32>, packet: &PacketCzCameraViewSave) -> Option<GameEvent> {
    let char_id = char_id?;
    Some(GameEvent::CharacterCameraViewUpdate(
        char_id,
        CameraView {
            outdoor_yaw: packet.outdoor_yaw,
            outdoor_pitch: packet.outdoor_pitch,
            outdoor_distance: packet.outdoor_distance,
            indoor_yaw: packet.indoor_yaw,
            indoor_pitch: packet.indoor_pitch,
            indoor_distance: packet.indoor_distance,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet() -> PacketCzCameraViewSave {
        let mut packet = PacketCzCameraViewSave::new(20120307);
        packet.set_outdoor_yaw(-18000);
        packet.set_outdoor_pitch(3500);
        packet.set_outdoor_distance(34567);
        packet.set_indoor_yaw(9000);
        packet.set_indoor_pitch(-2750);
        packet.set_indoor_distance(1500);
        packet
    }

    #[test]
    fn handle_camera_view_save_queues_update() {
        let event = camera_view_update_event(Some(150001), &packet());

        assert_eq!(
            event,
            Some(GameEvent::CharacterCameraViewUpdate(
                150001,
                CameraView {
                    outdoor_yaw: -18000,
                    outdoor_pitch: 3500,
                    outdoor_distance: 34567,
                    indoor_yaw: 9000,
                    indoor_pitch: -2750,
                    indoor_distance: 1500,
                }
            ))
        );
    }

    #[test]
    fn camera_view_save_without_character_is_ignored() {
        assert_eq!(camera_view_update_event(None, &packet()), None);
    }
}
