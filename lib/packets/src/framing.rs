use crate::codec::{Direction, PacketLen};
use crate::packets_parser::{client_packet_len, server_packet_len};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameLen {
    Known(usize),
    Incomplete,
    Unusable,
}

const MIN_HEADER_LEN: usize = 2;
const VARIABLE_HEADER_LEN: usize = 4;

pub fn frame_len(data: &[u8], dir: Direction) -> FrameLen {
    if data.len() < MIN_HEADER_LEN {
        return FrameLen::Incomplete;
    }
    let id = u16::from_le_bytes([data[0], data[1]]);
    let len = match dir {
        Direction::ClientToServer => client_packet_len(id),
        Direction::ServerToClient => server_packet_len(id),
    };
    match len {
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

    const DIR: Direction = Direction::ClientToServer;
    const CZ_REQUEST_MOVE: [u8; 2] = [0x37, 0x04];
    const CZ_PLAYER_CHAT: [u8; 2] = [0xF3, 0x00];

    #[test]
    fn fewer_than_two_bytes_is_incomplete() {
        assert_eq!(frame_len(&[], DIR), FrameLen::Incomplete);
        assert_eq!(frame_len(&[0x37], DIR), FrameLen::Incomplete);
    }

    #[test]
    fn fixed_packet_reports_its_base_len() {
        let expected = match client_packet_len(0x0437) {
            Some(PacketLen::Fixed(len)) => len,
            other => panic!("expected fixed, got {other:?}"),
        };
        assert_eq!(frame_len(&CZ_REQUEST_MOVE, DIR), FrameLen::Known(expected));
    }

    #[test]
    fn variable_packet_needs_four_bytes_then_uses_declared_length() {
        assert_eq!(
            frame_len(&[CZ_PLAYER_CHAT[0], CZ_PLAYER_CHAT[1], 9], DIR),
            FrameLen::Incomplete
        );
        assert_eq!(
            frame_len(&[CZ_PLAYER_CHAT[0], CZ_PLAYER_CHAT[1], 9, 0], DIR),
            FrameLen::Known(9)
        );
    }

    #[test]
    fn variable_packet_declaring_less_than_header_is_unusable() {
        assert_eq!(
            frame_len(&[CZ_PLAYER_CHAT[0], CZ_PLAYER_CHAT[1], 3, 0], DIR),
            FrameLen::Unusable
        );
    }

    #[test]
    fn unknown_packet_id_is_unusable() {
        assert_eq!(frame_len(&[0xFF, 0xFF, 0, 0], DIR), FrameLen::Unusable);
    }
}
