use crate::packets_parser::{is_variable_length, packet_len};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameLen {
    Known(usize),
    Incomplete,
    Unusable,
}

const MIN_HEADER_LEN: usize = 2;
const VARIABLE_HEADER_LEN: usize = 4;

const FIXED_BEFORE: [([u8; 2], u32); 1] = [([0x15, 0x08], 20120307)];

fn is_variable(packet_id: [u8; 2], packetver: u32) -> bool {
    let fixed_here = FIXED_BEFORE
        .iter()
        .any(|(id, first_variable_ver)| *id == packet_id && packetver < *first_variable_ver);
    !fixed_here && is_variable_length(packet_id, packetver)
}

pub fn frame_len(data: &[u8], packetver: u32) -> FrameLen {
    if data.len() < MIN_HEADER_LEN {
        return FrameLen::Incomplete;
    }
    let packet_id = [data[0], data[1]];
    if is_variable(packet_id, packetver) {
        if data.len() < VARIABLE_HEADER_LEN {
            return FrameLen::Incomplete;
        }
        let declared = u16::from_le_bytes([data[2], data[3]]) as usize;
        return if declared < VARIABLE_HEADER_LEN {
            FrameLen::Unusable
        } else {
            FrameLen::Known(declared)
        };
    }
    match packet_len(packet_id, packetver) {
        Some(len) if len >= MIN_HEADER_LEN => FrameLen::Known(len),
        _ => FrameLen::Unusable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACKETVER: u32 = 20120307;
    const CZ_REQUEST_MOVE: [u8; 2] = [0x37, 0x04];
    const CZ_PLAYER_CHAT: [u8; 2] = [0xF3, 0x00];

    #[test]
    fn fewer_than_two_bytes_is_incomplete() {
        assert_eq!(frame_len(&[], PACKETVER), FrameLen::Incomplete);
        assert_eq!(frame_len(&[0x37], PACKETVER), FrameLen::Incomplete);
    }

    #[test]
    fn fixed_packet_reports_its_base_len() {
        let expected = packet_len(CZ_REQUEST_MOVE, PACKETVER).unwrap();
        assert_eq!(frame_len(&CZ_REQUEST_MOVE, PACKETVER), FrameLen::Known(expected));
    }

    #[test]
    fn variable_packet_needs_four_bytes_then_uses_declared_length() {
        assert_eq!(
            frame_len(&[CZ_PLAYER_CHAT[0], CZ_PLAYER_CHAT[1], 9], PACKETVER),
            FrameLen::Incomplete
        );
        assert_eq!(
            frame_len(&[CZ_PLAYER_CHAT[0], CZ_PLAYER_CHAT[1], 9, 0], PACKETVER),
            FrameLen::Known(9)
        );
    }

    #[test]
    fn variable_packet_declaring_less_than_header_is_unusable() {
        assert_eq!(
            frame_len(&[CZ_PLAYER_CHAT[0], CZ_PLAYER_CHAT[1], 3, 0], PACKETVER),
            FrameLen::Unusable
        );
    }

    #[test]
    fn unknown_packet_id_is_unusable() {
        assert_eq!(frame_len(&[0xFF, 0xFF, 0, 0], PACKETVER), FrameLen::Unusable);
    }
}
