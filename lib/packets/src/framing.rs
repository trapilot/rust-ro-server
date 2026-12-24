use crate::codec::PacketLen;
use crate::packets_parser::{client_packet_len, server_packet_len};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameLen {
    Known(usize),
    Incomplete,
    Unusable,
}

const MIN_HEADER_LEN: usize = 2;
const VARIABLE_HEADER_LEN: usize = 4;

pub fn frame_len(data: &[u8]) -> FrameLen {
    frame_len_with(data, client_packet_len)
}

pub fn server_frame_len(data: &[u8]) -> FrameLen {
    frame_len_with(data, server_packet_len)
}

fn frame_len_with(data: &[u8], packet_len: fn(u16) -> Option<PacketLen>) -> FrameLen {
    if data.len() < MIN_HEADER_LEN {
        return FrameLen::Incomplete;
    }
    match packet_len(u16::from_le_bytes([data[0], data[1]])) {
        Some(PacketLen::Variable) => {
            if data.len() < VARIABLE_HEADER_LEN {
                return FrameLen::Incomplete;
            }
            let declared = u16::from_le_bytes([data[2], data[3]]) as usize;
            if declared < VARIABLE_HEADER_LEN {
                FrameLen::Unusable
            } else {
                FrameLen::Known(declared)
            }
        }
        Some(PacketLen::Fixed(len)) if len >= MIN_HEADER_LEN => FrameLen::Known(len),
        _ => FrameLen::Unusable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CZ_REQUEST_MOVE: [u8; 2] = [0x64, 0x03];
    const CZ_PLAYER_CHAT: [u8; 2] = [0xF3, 0x00];

    #[test]
    fn fewer_than_two_bytes_is_incomplete() {
        assert_eq!(frame_len(&[]), FrameLen::Incomplete);
        assert_eq!(frame_len(&[0x64]), FrameLen::Incomplete);
    }

    #[test]
    fn fixed_packet_reports_its_base_len() {
        let Some(PacketLen::Fixed(expected)) = client_packet_len(0x0364) else {
            panic!("CzRequestMove must be fixed");
        };
        assert_eq!(frame_len(&CZ_REQUEST_MOVE), FrameLen::Known(expected));
    }

    #[test]
    fn variable_packet_needs_four_bytes_then_uses_declared_length() {
        assert_eq!(
            frame_len(&[CZ_PLAYER_CHAT[0], CZ_PLAYER_CHAT[1], 9]),
            FrameLen::Incomplete
        );
        assert_eq!(
            frame_len(&[CZ_PLAYER_CHAT[0], CZ_PLAYER_CHAT[1], 9, 0]),
            FrameLen::Known(9)
        );
    }

    #[test]
    fn variable_packet_declaring_less_than_header_is_unusable() {
        assert_eq!(
            frame_len(&[CZ_PLAYER_CHAT[0], CZ_PLAYER_CHAT[1], 3, 0]),
            FrameLen::Unusable
        );
    }

    #[test]
    fn unknown_packet_id_is_unusable() {
        assert_eq!(frame_len(&[0xFF, 0xFF, 0, 0]), FrameLen::Unusable);
    }

    #[test]
    fn server_table_frames_server_packets() {
        assert_eq!(server_frame_len(&[0xFF, 0xFF, 0, 0]), FrameLen::Unusable);
        assert_eq!(server_frame_len(&[0x01, 0x0f]), FrameLen::Known(26));
    }
}
