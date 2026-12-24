mod common;

use std::collections::BTreeSet;

use common::{directions, find, parse_in, synthetic};
use packets::packets::{PacketCzPlayerChat, PacketZcNotifyChat};
use packets::{
    DecodeError, Dir, PACKETS, PACKETVER, PacketLen, client_packet_len, parse_client_packet, parse_server_packet, server_packet_len,
};

const MASKED_CLIENT: [&str; 6] = [
    "PacketCzGangsiRank",
    "PacketCzUseItem2",
    "PacketCzSsilistItemClick",
    "PacketCzPing",
    "PacketChDeleteChar4Reserved",
    "PacketCzReqDisconnect2",
];
const MASKED_SERVER: [&str; 4] = ["PacketZcAid2", "PacketMapConnection", "PacketHcDeleteChar4Reserved", "PacketZcReqDisconnectAck2"];

fn masked_for(dir: Dir) -> &'static [&'static str] {
    match dir {
        Dir::ClientToServer => &MASKED_CLIENT,
        _ => &MASKED_SERVER,
    }
}

fn own_buffer(info: &packets::PacketInfo) -> Vec<u8> {
    let mut packet = (info.new)();
    packet.fill_raw();
    let base = packet.raw().len();
    match info.len {
        PacketLen::Fixed(_) => {
            let mut buf = packet.raw().clone();
            buf[..2].copy_from_slice(&info.id.to_le_bytes());
            buf
        }
        PacketLen::Variable => synthetic(info.id.to_le_bytes(), base + 8, true),
    }
}

fn decoded_name(dir: Dir, info: &packets::PacketInfo) -> Result<String, DecodeError> {
    let buf = own_buffer(info);
    parse_in(dir, &buf).map(|packet| packet.name().to_string())
}

#[test]
fn client_table_decodes_own_packets() {
    assert!(PACKETS.len() > 700, "PACKETS has {} entries", PACKETS.len());
    for info in PACKETS.iter().filter(|info| directions(info).contains(&Dir::ClientToServer)) {
        let expected = if MASKED_CLIENT.contains(&info.name) { None } else { Some(info.name) };
        let got = decoded_name(Dir::ClientToServer, info);
        match expected {
            Some(name) => assert_eq!(got, Ok(name.to_string()), "{} 0x{:04x}", info.name, info.id),
            None => assert_ne!(got, Ok(info.name.to_string()), "{} should be masked", info.name),
        }
    }
}

#[test]
fn server_table_decodes_own_packets() {
    assert!(PACKETS.len() > 700, "PACKETS has {} entries", PACKETS.len());
    for info in PACKETS.iter().filter(|info| directions(info).contains(&Dir::ServerToClient)) {
        let expected = if MASKED_SERVER.contains(&info.name) { None } else { Some(info.name) };
        let got = decoded_name(Dir::ServerToClient, info);
        match expected {
            Some(name) => assert_eq!(got, Ok(name.to_string()), "{} 0x{:04x}", info.name, info.id),
            None => assert_ne!(got, Ok(info.name.to_string()), "{} should be masked", info.name),
        }
    }
}

#[test]
fn shadowed_packets_are_exactly_the_known_list() {
    assert!(PACKETS.len() > 700, "PACKETS has {} entries", PACKETS.len());
    for dir in [Dir::ClientToServer, Dir::ServerToClient] {
        let shadowed: BTreeSet<&str> = PACKETS
            .iter()
            .filter(|info| directions(info).contains(&dir))
            .filter(|info| decoded_name(dir, info) != Ok(info.name.to_string()))
            .map(|info| info.name)
            .collect();
        let known: BTreeSet<&str> = masked_for(dir).iter().copied().collect();
        assert_eq!(shadowed, known, "{dir:?}");
    }
}

#[test]
fn stale_band_ids_are_unknown_at_20111102() {
    for id in [[0xa7, 0x00], [0x37, 0x04], [0x85, 0x00]] {
        let mut buf = vec![0u8; 12];
        buf[..2].copy_from_slice(&id);
        assert_eq!(parse_client_packet(&buf).err(), Some(DecodeError::UnknownId(u16::from_le_bytes(id))));
    }
}

#[test]
fn truncated_input_never_panics_for_any_packet() {
    assert!(PACKETS.len() > 700, "PACKETS has {} entries", PACKETS.len());
    assert_eq!(parse_client_packet(&[]).err(), Some(DecodeError::Truncated));
    assert_eq!(parse_client_packet(&[0xf3]).err(), Some(DecodeError::Truncated));
    assert_eq!(parse_client_packet(&[0xf3, 0x00, 0x04, 0x00]).err(), Some(DecodeError::Truncated));
    assert_eq!(parse_server_packet(&[]).err(), Some(DecodeError::Truncated));
    for info in PACKETS.iter() {
        for dir in directions(info) {
            let full = own_buffer(info);
            let winner = parse_in(dir, &full).map(|packet| packet.name() == info.name).unwrap_or(false);
            let mut base = (info.new)();
            base.fill_raw();
            let base_len = base.raw().len();
            for k in 0..full.len() {
                let outcome = parse_in(dir, &full[..k]);
                if winner && k < base_len {
                    assert!(outcome.is_err(), "{} {dir:?} prefix {k} of {} decoded", info.name, full.len());
                }
            }
        }
    }
}

struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
}

#[test]
fn random_input_never_panics() {
    assert!(PACKETS.len() > 700, "PACKETS has {} entries", PACKETS.len());
    let mut rng = Lcg(0x5eed);
    for _ in 0..20_000 {
        let len = (rng.next() % 300) as usize;
        let mut buf: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        if len >= 2 {
            let id = PACKETS[(rng.next() as usize) % PACKETS.len()].id;
            buf[..2].copy_from_slice(&id.to_le_bytes());
        }
        let _ = parse_client_packet(&buf);
        let _ = parse_server_packet(&buf);
    }
}

#[test]
fn packet_len_table_agrees_with_structs() {
    assert!(PACKETS.len() > 700, "PACKETS has {} entries", PACKETS.len());
    assert_eq!(client_packet_len(0x00f3), Some(PacketLen::Variable));
    for info in PACKETS.iter() {
        for dir in directions(info) {
            let table_len = match dir {
                Dir::ClientToServer => client_packet_len(info.id),
                _ => server_packet_len(info.id),
            };
            if decoded_name(dir, info) != Ok(info.name.to_string()) {
                continue;
            }
            assert_eq!(table_len, Some(info.len), "{} {dir:?}", info.name);
            if let PacketLen::Fixed(len) = info.len {
                let mut packet = (info.new)();
                packet.fill_raw();
                assert_eq!(packet.raw().len(), len, "{} encodes to its BASE_LEN", info.name);
                assert_eq!(parse_in(dir, &own_buffer(info)).unwrap().raw().len(), len, "{} decodes BASE_LEN bytes", info.name);
            }
        }
    }
}

#[test]
fn fill_raw_sets_packet_length() {
    let mut chat = (find("PacketCzPlayerChat").new)();
    chat.as_any_mut().downcast_mut::<PacketCzPlayerChat>().unwrap().set_msg("hello".to_string());
    chat.fill_raw();
    assert_eq!(chat.raw().len(), 9);
    assert_eq!(chat.raw()[2..4], 9u16.to_le_bytes());
    assert_eq!(chat.as_any().downcast_ref::<PacketCzPlayerChat>().unwrap().packet_length, 9);

    let mut notify = (find("PacketZcNotifyChat").new)();
    notify.as_any_mut().downcast_mut::<PacketZcNotifyChat>().unwrap().set_msg("hello world".to_string());
    notify.fill_raw();
    assert_eq!(notify.raw().len(), 8 + 11);
    assert_eq!(notify.raw()[2..4], 19u16.to_le_bytes());
    assert_eq!(notify.as_any().downcast_ref::<PacketZcNotifyChat>().unwrap().packet_length, 19);
    assert_eq!(find("PacketZcNotifyChat").len, PacketLen::Variable);
}

#[test]
fn packetver_const_matches_config_template() {
    let template = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../config.template.json")).unwrap();
    let after_key = template.split("\"packetver\"").nth(1).expect("packetver key in config.template.json");
    let digits: String = after_key.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect();
    assert_eq!(PACKETVER, digits.parse::<u32>().unwrap());
}
