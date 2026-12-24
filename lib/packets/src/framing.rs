use crate::packets_parser::{is_variable_length, packet_len};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameLen {
    Known(usize),
    Incomplete,
    Unusable,
}

pub fn frame_len(data: &[u8], packetver: u32) -> FrameLen {
    let _ = (data, packetver, is_variable_length, packet_len);
    todo!("frame_len")
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACKETVER: u32 = 20120307;
    const CZ_REQUEST_MOVE: [u8; 2] = [0x37, 0x04];
    const CZ_PLAYER_CHAT: [u8; 2] = [0xf3, 0x00];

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
        assert_eq!(frame_len(&[CZ_PLAYER_CHAT[0], CZ_PLAYER_CHAT[1], 9], PACKETVER), FrameLen::Incomplete);
        assert_eq!(frame_len(&[CZ_PLAYER_CHAT[0], CZ_PLAYER_CHAT[1], 9, 0], PACKETVER), FrameLen::Known(9));
    }

    #[test]
    fn variable_packet_declaring_less_than_header_is_unusable() {
        assert_eq!(frame_len(&[CZ_PLAYER_CHAT[0], CZ_PLAYER_CHAT[1], 3, 0], PACKETVER), FrameLen::Unusable);
    }

    #[test]
    fn unknown_packet_id_is_unusable() {
        assert_eq!(frame_len(&[0xff, 0xff, 0, 0], PACKETVER), FrameLen::Unusable);
    }
}
