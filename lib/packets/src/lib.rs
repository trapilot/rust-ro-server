#![allow(clippy::all)]
#![allow(unused_braces)]
#![allow(unused_parens)]

pub mod packets;
pub mod packets_impl;
pub mod packets_parser;
pub mod packets_print;
mod print;

#[cfg(test)]
mod tests {
    use crate::packets::{
        Packet, PacketCzJxMount, PacketCzJxPkMode, PacketCzPosture, PacketCzRenameMer, PacketCzRequestMove, PacketZcJxMoveMode,
        PacketZcJxStamina, PacketZcPosture,
    };
    use crate::packets_parser::{is_variable_length, packet_len, parse, parse_json};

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

    #[test]
    fn test_posture_packets_roundtrip() {
        for packetver in [20120307, 20111102] {
            let mut request = PacketCzPosture::new(packetver);
            request.set_posture(1);
            request.fill_raw();
            assert_eq!(request.raw, vec![0x04, 0x7A, 1]);
            assert_eq!(packet_len([0x04, 0x7A], packetver), Some(3));
            assert!(!is_variable_length([0x04, 0x7A], packetver));
            let parsed = parse(&request.raw, packetver);
            assert_eq!(parsed.as_any().downcast_ref::<PacketCzPosture>().unwrap().posture, 1);

            let mut posture = PacketZcPosture::new(packetver);
            posture.set_aid(150000);
            posture.set_posture(1);
            posture.fill_raw();
            assert_eq!(posture.raw, vec![0x05, 0x7A, 0xF0, 0x49, 0x02, 0x00, 1]);
            assert_eq!(packet_len([0x05, 0x7A], packetver), Some(7));
            assert!(!is_variable_length([0x05, 0x7A], packetver));
            let parsed = parse(&posture.raw, packetver);
            let parsed = parsed.as_any().downcast_ref::<PacketZcPosture>().unwrap();
            assert_eq!((parsed.aid, parsed.posture), (150000, 1));
        }
    }

    #[test]
    fn test_jx_move_mode_packets_roundtrip() {
        for packetver in [20120307, 20111102] {
            let mut pk_mode = PacketCzJxPkMode::new(packetver);
            pk_mode.set_on(1);
            pk_mode.fill_raw();
            assert_eq!(pk_mode.raw, vec![0x00, 0x7A, 1]);
            let parsed = parse(&pk_mode.raw, packetver);
            assert_eq!(parsed.as_any().downcast_ref::<PacketCzJxPkMode>().unwrap().on, 1);

            let mut mount = PacketCzJxMount::new(packetver);
            mount.set_mount(1);
            mount.fill_raw();
            assert_eq!(mount.raw, vec![0x01, 0x7A, 1]);
            let parsed = parse(&mount.raw, packetver);
            assert_eq!(parsed.as_any().downcast_ref::<PacketCzJxMount>().unwrap().mount, 1);

            let mut stamina = PacketZcJxStamina::new(packetver);
            stamina.set_stamina(300);
            stamina.set_max_stamina(1000);
            stamina.fill_raw();
            assert_eq!(stamina.raw, vec![0x02, 0x7A, 0x2C, 0x01, 0xE8, 0x03]);
            let parsed = parse(&stamina.raw, packetver);
            let parsed = parsed.as_any().downcast_ref::<PacketZcJxStamina>().unwrap();
            assert_eq!((parsed.stamina, parsed.max_stamina), (300, 1000));

            let mut move_mode = PacketZcJxMoveMode::new(packetver);
            move_mode.set_aid(150000);
            move_mode.set_pk_mode(1);
            move_mode.set_mounted(0);
            move_mode.set_walking(1);
            move_mode.set_speed_percent(-50);
            move_mode.fill_raw();
            assert_eq!(move_mode.raw.len(), 11);
            assert_eq!(move_mode.raw[..2], [0x03, 0x7A]);
            let parsed = parse(&move_mode.raw, packetver);
            let parsed = parsed.as_any().downcast_ref::<PacketZcJxMoveMode>().unwrap();
            assert_eq!(
                (parsed.aid, parsed.pk_mode, parsed.mounted, parsed.walking, parsed.speed_percent),
                (150000, 1, 0, 1, -50)
            );

            for (id, len) in [([0x00, 0x7A], 3), ([0x01, 0x7A], 3), ([0x02, 0x7A], 6), ([0x03, 0x7A], 11)] {
                assert_eq!(packet_len(id, packetver), Some(len));
                assert!(!is_variable_length(id, packetver));
            }
        }
    }
}
