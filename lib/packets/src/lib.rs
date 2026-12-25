#![allow(clippy::all)]
#![allow(unused_braces)]
#![allow(unused_parens)]

pub mod codec;
pub mod framing;
pub mod packets;
pub mod packets_impl;
pub mod packets_parser;
pub mod packets_print;
mod print;

pub use codec::{DecodeError, Direction, PacketInfo, PacketLen};
pub use packets_parser::{client_packet_len, parse_client_packet, parse_server_packet, server_packet_len, PACKETS, PACKETVER};

#[cfg(test)]
mod tests {
    use crate::packets::{
        Packet, PacketCzCameraViewSave, PacketCzReqMobStatus, PacketCzRequestMove, PacketZcCameraView, PacketZcMobStatus,
    };
    use crate::{client_packet_len, parse_client_packet, parse_server_packet, server_packet_len, PacketLen};

    #[test]
    fn move_packet_dest_round_trips_through_raw() {
        let mut request_move = PacketCzRequestMove::new();
        let x: u16 = 100;
        let y: u16 = 140;
        let dir: u16 = 6;
        let mut move_data: [u8; 3] = [0; 3];
        move_data[0] = (x >> 2) as u8;
        move_data[1] = ((x << 6) | ((y >> 4) & 0x3F)) as u8;
        move_data[2] = ((y << 4) | (dir & 0xF)) as u8;
        request_move.set_dest(move_data);
        request_move.fill_raw();
        let packet = parse_client_packet(request_move.raw()).unwrap();
        let parsed = packet.as_any().downcast_ref::<PacketCzRequestMove>().unwrap();
        assert_eq!(parsed.dest, request_move.dest);
    }

    const CAMERA_VALUES: [i32; 6] = [-18000, 3500, 34567, 9000, -2750, 1500];

    #[test]
    fn camera_view_save_round_trip() {
        let mut packet = PacketCzCameraViewSave::new();
        packet.set_outdoor_yaw(CAMERA_VALUES[0]);
        packet.set_outdoor_pitch(CAMERA_VALUES[1]);
        packet.set_outdoor_distance(CAMERA_VALUES[2]);
        packet.set_indoor_yaw(CAMERA_VALUES[3]);
        packet.set_indoor_pitch(CAMERA_VALUES[4]);
        packet.set_indoor_distance(CAMERA_VALUES[5]);
        packet.fill_raw();

        assert_eq!(packet.raw().len(), 26);
        assert_eq!(packet.raw()[..2], [0x00, 0x0f]);
        assert_eq!(client_packet_len(0x0f00), Some(PacketLen::Fixed(26)));
        let parsed = parse_client_packet(packet.raw()).unwrap();
        let parsed = parsed.as_any().downcast_ref::<PacketCzCameraViewSave>().unwrap();
        assert_eq!(
            [
                parsed.outdoor_yaw,
                parsed.outdoor_pitch,
                parsed.outdoor_distance,
                parsed.indoor_yaw,
                parsed.indoor_pitch,
                parsed.indoor_distance
            ],
            CAMERA_VALUES
        );
    }

    #[test]
    fn camera_view_round_trip() {
        let mut packet = PacketZcCameraView::new();
        packet.set_outdoor_yaw(CAMERA_VALUES[0]);
        packet.set_outdoor_pitch(CAMERA_VALUES[1]);
        packet.set_outdoor_distance(CAMERA_VALUES[2]);
        packet.set_indoor_yaw(CAMERA_VALUES[3]);
        packet.set_indoor_pitch(CAMERA_VALUES[4]);
        packet.set_indoor_distance(CAMERA_VALUES[5]);
        packet.fill_raw();

        assert_eq!(packet.raw().len(), 26);
        assert_eq!(packet.raw()[..2], [0x01, 0x0f]);
        assert_eq!(server_packet_len(0x0f01), Some(PacketLen::Fixed(26)));
        let parsed = parse_server_packet(packet.raw()).unwrap();
        let parsed = parsed.as_any().downcast_ref::<PacketZcCameraView>().unwrap();
        assert_eq!(
            [
                parsed.outdoor_yaw,
                parsed.outdoor_pitch,
                parsed.outdoor_distance,
                parsed.indoor_yaw,
                parsed.indoor_pitch,
                parsed.indoor_distance
            ],
            CAMERA_VALUES
        );
    }

    #[test]
    fn mob_status_packet_roundtrip() {
        let mut packet = PacketZcMobStatus::new();
        packet.set_gid(110000005);
        packet.set_level(12);
        packet.set_hp(1234);
        packet.set_max_hp(5000);
        packet.fill_raw();

        assert_eq!(packet.raw().len(), 16);
        assert_eq!(packet.raw()[..2], [0x03, 0x0f]);
        assert_eq!(server_packet_len(0x0f03), Some(PacketLen::Fixed(16)));
        let parsed = parse_server_packet(packet.raw()).unwrap();
        let parsed = parsed.as_any().downcast_ref::<PacketZcMobStatus>().unwrap();
        assert_eq!((parsed.gid, parsed.level, parsed.hp, parsed.max_hp), (110000005, 12, 1234, 5000));
    }

    #[test]
    fn req_mob_status_packet_roundtrip() {
        let mut packet = PacketCzReqMobStatus::new();
        packet.set_gid(110000005);
        packet.fill_raw();

        assert_eq!(packet.raw().len(), 6);
        assert_eq!(packet.raw()[..2], [0x02, 0x0f]);
        assert_eq!(client_packet_len(0x0f02), Some(PacketLen::Fixed(6)));
        let parsed = parse_client_packet(packet.raw()).unwrap();
        let parsed = parsed.as_any().downcast_ref::<PacketCzReqMobStatus>().unwrap();
        assert_eq!(parsed.gid, 110000005);
    }
}
