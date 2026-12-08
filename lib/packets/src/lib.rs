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
        MentorshipMember, Packet, PacketCzJxMount, PacketCzJxPkMode, PacketCzMentorship, PacketCzMentorshipReply, PacketCzPosture,
        PacketCzRenameMer, PacketCzRequestMove, PacketZcJxMoveMode, PacketZcJxStamina, PacketZcMentorshipInvite, PacketZcMentorshipList,
        PacketZcMentorshipResult, PacketZcPosture,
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

    fn name24(value: &str) -> [char; 24] {
        let mut name = [0 as char; 24];
        value.chars().take(23).enumerate().for_each(|(index, c)| name[index] = c);
        name
    }

    #[test]
    fn test_mentorship_packets_roundtrip() {
        for packetver in [20120307, 20111102] {
            let mut request = PacketCzMentorship::new(packetver);
            request.set_action(4);
            request.set_target_id(150001);
            request.fill_raw();
            assert_eq!(request.raw, vec![0x06, 0x7A, 4, 0xF1, 0x49, 0x02, 0x00]);
            let parsed = parse(&request.raw, packetver);
            let parsed = parsed.as_any().downcast_ref::<PacketCzMentorship>().unwrap();
            assert_eq!((parsed.action, parsed.target_id), (4, 150001));

            let mut reply = PacketCzMentorshipReply::new(packetver);
            reply.set_action(2);
            reply.set_inviter_id(150000);
            reply.set_accept(1);
            reply.fill_raw();
            assert_eq!(reply.raw, vec![0x07, 0x7A, 2, 0xF0, 0x49, 0x02, 0x00, 1]);
            let parsed = parse(&reply.raw, packetver);
            let parsed = parsed.as_any().downcast_ref::<PacketCzMentorshipReply>().unwrap();
            assert_eq!((parsed.action, parsed.inviter_id, parsed.accept), (2, 150000, 1));

            let mut invite = PacketZcMentorshipInvite::new(packetver);
            invite.set_action(1);
            invite.set_inviter_id(150000);
            invite.set_name(name24("Master"));
            invite.fill_raw();
            assert_eq!(invite.raw.len(), 31);
            assert_eq!(invite.raw[..7], [0x08, 0x7A, 1, 0xF0, 0x49, 0x02, 0x00]);
            let parsed = parse(&invite.raw, packetver);
            let parsed = parsed.as_any().downcast_ref::<PacketZcMentorshipInvite>().unwrap();
            assert_eq!((parsed.action, parsed.inviter_id, parsed.name), (1, 150000, name24("Master")));

            let mut result = PacketZcMentorshipResult::new(packetver);
            result.set_result(13);
            result.set_name(name24("Pupil"));
            result.fill_raw();
            assert_eq!(result.raw.len(), 27);
            assert_eq!(result.raw[..4], [0x09, 0x7A, 13, b'P']);
            let parsed = parse(&result.raw, packetver);
            let parsed = parsed.as_any().downcast_ref::<PacketZcMentorshipResult>().unwrap();
            assert_eq!((parsed.result, parsed.name), (13, name24("Pupil")));

            for count in [0u32, 2] {
                let members: Vec<MentorshipMember> = (0..count)
                    .map(|index| {
                        let mut member = MentorshipMember::new(packetver);
                        member.set_char_id(150000 + index);
                        member.set_role(index as u8);
                        member.set_level(99);
                        member.set_online(1);
                        member.set_name(name24("Member"));
                        member.fill_raw();
                        member
                    })
                    .collect();
                let length = PacketZcMentorshipList::base_len(packetver) + MentorshipMember::base_len(packetver) * members.len();
                let mut list = PacketZcMentorshipList::new(packetver);
                list.set_members(members);
                list.set_packet_length(length as i16);
                list.fill_raw();
                assert_eq!(list.raw.len(), 4 + 32 * count as usize);
                assert_eq!(list.raw[..4], [0x0A, 0x7A, (4 + 32 * count) as u8, 0]);
                let parsed = parse(&list.raw, packetver);
                let parsed = parsed.as_any().downcast_ref::<PacketZcMentorshipList>().unwrap();
                let fields: Vec<(u32, u8, u16, u8, [char; 24])> = parsed
                    .members
                    .iter()
                    .map(|m| (m.char_id, m.role, m.level, m.online, m.name))
                    .collect();
                let expected: Vec<(u32, u8, u16, u8, [char; 24])> = (0..count)
                    .map(|index| (150000 + index, index as u8, 99, 1, name24("Member")))
                    .collect();
                assert_eq!(fields, expected);
            }

            for (id, len) in [([0x06, 0x7A], 7), ([0x07, 0x7A], 8), ([0x08, 0x7A], 31), ([0x09, 0x7A], 27)] {
                assert_eq!(packet_len(id, packetver), Some(len));
                assert!(!is_variable_length(id, packetver));
            }
            assert!(is_variable_length([0x0A, 0x7A], packetver));
        }
    }
}
