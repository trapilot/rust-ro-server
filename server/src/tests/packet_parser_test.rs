// request_handler routes by downcasting to the struct parse() returns. These
// ids used to have a second, never-parsed definition that the handler routed
// on, so Exit and char delete reservation silently fell through. Pin the struct
// each supported packetver resolves to.
use packets::packets::{
    Packet, PacketBiPing, PacketChDeleteCharCancel, PacketChDeleteCharReserved, PacketCzReqDisconnect, PacketCzReqName,
    PacketCzRequestMove, PacketCzRequestTime, PacketCzUseItem, PacketCzUseSkill, PacketHcDeleteCharCancel, PacketHcDeleteCharReserved,
    PacketZcAckReqDisconnect, PacketZcAid,
};
use packets::packets_parser::{packet_len, parse};

const SUPPORTED_PACKETVERS: [u32; 3] = [20111102, 20120229, 20120307];

fn raw_bytes<P: Packet>(mut packet: P) -> Vec<u8> {
    packet.fill_raw();
    packet.raw().clone()
}

fn assert_parses_as<T: Packet + 'static>(bytes: &[u8], packetver: u32) {
    let parsed = parse(bytes, packetver);
    assert!(
        parsed.as_any().downcast_ref::<T>().is_some(),
        "packetver {packetver}: id {:02x}{:02x} parsed as {}, expected {}",
        bytes[1],
        bytes[0],
        parsed.name(),
        std::any::type_name::<T>()
    );
    assert_eq!(
        parsed.raw().len(),
        bytes.len(),
        "packetver {packetver}: {} consumed a wrong length",
        parsed.name()
    );
    assert_eq!(
        packet_len([bytes[0], bytes[1]], packetver),
        Some(bytes.len()),
        "packetver {packetver}: packet_len disagrees with {}",
        parsed.name()
    );
}

#[test]
fn routed_packets_resolve_to_the_struct_the_handler_downcasts_to() {
    for packetver in SUPPORTED_PACKETVERS {
        assert_parses_as::<PacketCzReqDisconnect>(&raw_bytes(PacketCzReqDisconnect::new(packetver)), packetver);
        assert_parses_as::<PacketZcAckReqDisconnect>(&raw_bytes(PacketZcAckReqDisconnect::new(packetver)), packetver);
        assert_parses_as::<PacketChDeleteCharReserved>(&raw_bytes(PacketChDeleteCharReserved::new(packetver)), packetver);
        assert_parses_as::<PacketHcDeleteCharReserved>(&raw_bytes(PacketHcDeleteCharReserved::new(packetver)), packetver);
        assert_parses_as::<PacketChDeleteCharCancel>(&raw_bytes(PacketChDeleteCharCancel::new(packetver)), packetver);
        assert_parses_as::<PacketHcDeleteCharCancel>(&raw_bytes(PacketHcDeleteCharCancel::new(packetver)), packetver);
        assert_parses_as::<PacketZcAid>(&raw_bytes(PacketZcAid::new(packetver)), packetver);
        assert_parses_as::<PacketBiPing>(&raw_bytes(PacketBiPing::new(packetver)), packetver);
    }
}

#[test]
fn removed_alias_ids_still_resolve_to_a_known_struct() {
    // Byte layouts the old aliases claimed; an id falling through to PacketUnknown
    // would swallow the rest of the read buffer.
    assert_parses_as::<PacketCzRequestMove>(&[0x5F, 0x03, 0x27, 0x89, 0xE0], 20111102);
    assert_parses_as::<PacketCzRequestTime>(&[0x60, 0x03, 0x01, 0x00, 0x00, 0x00], 20111102);
    assert_parses_as::<PacketCzReqName>(&[0x68, 0x03, 0x01, 0x00, 0x00, 0x00], 20120229);
    assert_parses_as::<PacketCzUseSkill>(&[0x38, 0x04, 0x01, 0x00, 0x1C, 0x00, 0x01, 0x00, 0x00, 0x00], 20120229);
    assert_parses_as::<PacketCzUseItem>(&[0x39, 0x04, 0x02, 0x00, 0x01, 0x00, 0x00, 0x00], 20120307);
    assert_parses_as::<PacketBiPing>(&[0x87, 0x01, 0x01, 0x00, 0x00, 0x00], 20120307);
}

#[test]
fn ping_followed_by_request_time_splits_on_the_ping_length() {
    let packetver = 20120229;
    let mut stream = raw_bytes(PacketBiPing::new(packetver));
    let ping_len = stream.len();
    stream.extend(raw_bytes(PacketCzRequestTime::new(packetver)));

    let first = parse(&stream, packetver);
    assert!(first.as_any().downcast_ref::<PacketBiPing>().is_some());
    assert_eq!(first.raw().len(), ping_len);
    let second = parse(&stream[ping_len..], packetver);
    assert!(second.as_any().downcast_ref::<PacketCzRequestTime>().is_some());
}

mod framing {
    use packets::packets::{Packet, PacketCzReqDisconnect};

    use crate::util::packet::{FrameError, FrameLen, drain_frames, frame_len};

    const PACKETVER: u32 = 20120307;
    const MAX_FRAME: usize = 4096;
    const CHAT_ID: [u8; 2] = [0xF3, 0x00];

    fn fixed_frame() -> Vec<u8> {
        let mut packet = PacketCzReqDisconnect::new(PACKETVER);
        packet.fill_raw();
        packet.raw().clone()
    }

    fn variable_frame(payload_len: usize) -> Vec<u8> {
        let total = (4 + payload_len) as u16;
        let mut frame = vec![CHAT_ID[0], CHAT_ID[1]];
        frame.extend(total.to_le_bytes());
        frame.extend(std::iter::repeat_n(0x41, payload_len));
        frame
    }

    #[test]
    fn drain_two_fixed_frames() {
        let frame = fixed_frame();
        let mut buffer = [frame.clone(), frame.clone()].concat();
        let frames = drain_frames(&mut buffer, PACKETVER, MAX_FRAME).unwrap();
        assert_eq!(frames, vec![frame.clone(), frame]);
        assert!(buffer.is_empty());
    }

    #[test]
    fn drain_waits_for_split_frame() {
        let frame = fixed_frame();
        let (head, tail) = frame.split_at(3);
        let mut buffer = head.to_vec();
        assert!(drain_frames(&mut buffer, PACKETVER, MAX_FRAME).unwrap().is_empty());
        assert_eq!(buffer, head);
        buffer.extend_from_slice(tail);
        assert_eq!(drain_frames(&mut buffer, PACKETVER, MAX_FRAME).unwrap(), vec![frame]);
        assert!(buffer.is_empty());
    }

    #[test]
    fn frame_len_one_byte_incomplete() {
        assert_eq!(frame_len(&[0x60], PACKETVER, MAX_FRAME), FrameLen::Incomplete);
    }

    #[test]
    fn frame_len_variable_header_incomplete() {
        assert_eq!(
            frame_len(&[CHAT_ID[0], CHAT_ID[1], 0x08], PACKETVER, MAX_FRAME),
            FrameLen::Incomplete
        );
    }

    #[test]
    fn drain_rejects_declared_len_below_header() {
        let mut buffer = vec![CHAT_ID[0], CHAT_ID[1], 0x02, 0x00];
        assert_eq!(drain_frames(&mut buffer, PACKETVER, MAX_FRAME), Err(FrameError));
    }

    #[test]
    fn drain_rejects_oversized_frame() {
        let mut buffer = variable_frame(MAX_FRAME);
        assert_eq!(drain_frames(&mut buffer, PACKETVER, MAX_FRAME), Err(FrameError));
    }

    #[test]
    fn drain_drops_rest_after_unknown_id() {
        let good = fixed_frame();
        let mut buffer = [good.clone(), vec![0xFF, 0xFF, 0x01, 0x02, 0x03]].concat();
        assert_eq!(drain_frames(&mut buffer, PACKETVER, MAX_FRAME).unwrap(), vec![good]);
        assert!(buffer.is_empty());
    }

    #[test]
    fn drain_keeps_partial_tail() {
        let chat = variable_frame(4);
        let fixed = fixed_frame();
        let tail = &fixed[..3];
        let mut buffer = [chat.clone(), tail.to_vec()].concat();
        assert_eq!(drain_frames(&mut buffer, PACKETVER, MAX_FRAME).unwrap(), vec![chat]);
        assert_eq!(buffer, tail);
    }
}
