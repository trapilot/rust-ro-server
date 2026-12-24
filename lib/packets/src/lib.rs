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
pub mod stub;

pub use codec::{DecodeError, Dir, PacketInfo, PacketLen, Reader};
pub use stub::{PACKETS, PACKETVER, client_packet_len, parse_client_packet, parse_server_packet, server_packet_len};

#[cfg(test)]
mod tests {
    use crate::packets::{
        Packet, PacketCzCameraViewSave, PacketCzRenameMer, PacketCzReqMobStatus, PacketCzRequestMove, PacketZcCameraView, PacketZcMobStatus,
    };
    use crate::packets_parser::{packet_len, parse, parse_json};

    #[test]
    fn json_serde_when_packet_contains_position() {
        // Given
        let mut request_move = PacketCzRequestMove::new(20120307);
        let x: u16 = 100;
        let y: u16 = 140;
        let dir: u16 = 6;
        let mut move_data: [u8; 3] = [0; 3];
        move_data[0] = (x >> 2) as u8;
        move_data[1] = ((x << 6) | ((y >> 4) & 0x3F)) as u8;
        move_data[2] = ((y << 4) | (dir & 0xF)) as u8;
        request_move.set_dest(move_data);
        // When
        let json = request_move.to_json(20120307);
        let packet = parse_json(json.as_str(), 20120307).unwrap();
        let request_move_from_json = packet.as_any().downcast_ref::<PacketCzRequestMove>().unwrap();
        // Then
        assert_eq!(request_move_from_json.dest, request_move.dest);
    }
    #[test]
    fn json_serde_when_packet_contains_string() {
        // Given
        let mut rename_mer = PacketCzRenameMer::new(20120307);
        let mut name: [char; 24] = [0 as char; 24];
        name[0] = 'A';
        name[1] = 'R';
        name[2] = 'C';
        name[3] = 'H';
        rename_mer.set_name(name);
        // When
        let json = rename_mer.to_json(20120307);
        let packet = parse_json(json.as_str(), 20120307).unwrap();
        let rename_mer_from_json = packet.as_any().downcast_ref::<PacketCzRenameMer>().unwrap();
        // Then
        assert_eq!(rename_mer_from_json.name, rename_mer.name);
    }

    const CAMERA_PACKET_VERSIONS: [u32; 2] = [20120307, 20111102];
    const CAMERA_VALUES: [i32; 6] = [-18000, 3500, 34567, 9000, -2750, 1500];

    #[test]
    fn camera_view_save_round_trip() {
        for packetver in CAMERA_PACKET_VERSIONS {
            let mut packet = PacketCzCameraViewSave::new(packetver);
            packet.set_outdoor_yaw(CAMERA_VALUES[0]);
            packet.set_outdoor_pitch(CAMERA_VALUES[1]);
            packet.set_outdoor_distance(CAMERA_VALUES[2]);
            packet.set_indoor_yaw(CAMERA_VALUES[3]);
            packet.set_indoor_pitch(CAMERA_VALUES[4]);
            packet.set_indoor_distance(CAMERA_VALUES[5]);
            packet.fill_raw();

            assert_eq!(packet.raw().len(), 26);
            assert_eq!(packet.raw()[..2], [0x00, 0x0f]);
            assert_eq!(packet_len([0x00, 0x0f], packetver), Some(26));
            let parsed = parse(packet.raw(), packetver);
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
    }

    #[test]
    fn camera_view_round_trip() {
        for packetver in CAMERA_PACKET_VERSIONS {
            let mut packet = PacketZcCameraView::new(packetver);
            packet.set_outdoor_yaw(CAMERA_VALUES[0]);
            packet.set_outdoor_pitch(CAMERA_VALUES[1]);
            packet.set_outdoor_distance(CAMERA_VALUES[2]);
            packet.set_indoor_yaw(CAMERA_VALUES[3]);
            packet.set_indoor_pitch(CAMERA_VALUES[4]);
            packet.set_indoor_distance(CAMERA_VALUES[5]);
            packet.fill_raw();

            assert_eq!(packet.raw().len(), 26);
            assert_eq!(packet.raw()[..2], [0x01, 0x0f]);
            assert_eq!(packet_len([0x01, 0x0f], packetver), Some(26));
            let parsed = parse(packet.raw(), packetver);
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
    }

    fn assert_mob_status_round_trip(packetver: u32) {
        let mut packet = PacketZcMobStatus::new(packetver);
        packet.set_gid(110000005);
        packet.set_level(12);
        packet.set_hp(1234);
        packet.set_max_hp(5000);
        packet.fill_raw();

        assert_eq!(packet.raw().len(), 16);
        assert_eq!(packet.raw()[..2], [0x03, 0x0f]);
        assert_eq!(packet_len([0x03, 0x0f], packetver), Some(16));
        let parsed = parse(packet.raw(), packetver);
        let parsed = parsed.as_any().downcast_ref::<PacketZcMobStatus>().unwrap();
        assert_eq!(
            (parsed.gid, parsed.level, parsed.hp, parsed.max_hp),
            (110000005, 12, 1234, 5000)
        );
    }

    #[test]
    fn mob_status_packet_roundtrip_20120307() {
        assert_mob_status_round_trip(20120307);
    }

    #[test]
    fn mob_status_packet_roundtrip_20111102() {
        assert_mob_status_round_trip(20111102);
    }

    #[test]
    fn req_mob_status_packet_roundtrip() {
        for packetver in CAMERA_PACKET_VERSIONS {
            let mut packet = PacketCzReqMobStatus::new(packetver);
            packet.set_gid(110000005);
            packet.fill_raw();

            assert_eq!(packet.raw().len(), 6);
            assert_eq!(packet.raw()[..2], [0x02, 0x0f]);
            assert_eq!(packet_len([0x02, 0x0f], packetver), Some(6));
            let parsed = parse(packet.raw(), packetver);
            let parsed = parsed.as_any().downcast_ref::<PacketCzReqMobStatus>().unwrap();
            assert_eq!(parsed.gid, 110000005);
        }
    }
}
