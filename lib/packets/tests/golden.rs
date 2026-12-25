use std::collections::{HashMap, HashSet};
use std::panic::{catch_unwind, AssertUnwindSafe};

use packets::packets::{Packet, PacketCzPlayerChat, PacketZcNotifyChat};
use packets::{
    client_packet_len, parse_client_packet, parse_server_packet, server_packet_len, DecodeError, Direction, PacketInfo, PacketLen, PACKETS,
    PACKETVER,
};

const GOLDEN: &str = include_str!("golden_20120307.tsv");
const TEMPLATE_CONFIG: &str = include_str!("../../../config.template.json");

const FIXED_WITH_LENGTH_FIELD: [&str; 13] = [
    "PacketZcNotifyInitchar",
    "PacketCaAcceptLogin2",
    "PacketZcEsList",
    "PacketCzItemlistwinRes",
    "PacketChCheckbot",
    "PacketHcCheckbotResult",
    "PacketZcNotifyMoveentry7",
    "PacketZcNotifyNewentry5",
    "PacketZcNotifyStandentry5",
    "PacketZcDefineCheck",
    "PacketAcOtpAuthAck",
    "PacketCzSearchStoreInfo",
    "PacketZcNotifyStandentry7",
];

const BOOL_OFFSETS: [(&str, usize); 5] = [
    ("PacketZcNotifyMoveentry7", 57),
    ("PacketZcNotifyNewentry5", 53),
    ("PacketZcNotifyStandentry5", 53),
    ("PacketZcNotifyStandentry7", 53),
    ("PacketZcNotifyStandentry7", 73),
];

const REMOVED_DUPLICATES: [&str; 76] = [
    "PacketAcAcceptLogin2",
    "PacketAcRefuseLogin",
    "PacketAcRefuseLoginR3",
    "PacketCaLogin2",
    "PacketCaLogin3",
    "PacketCaLogin4",
    "PacketChDeleteChar",
    "PacketChDeleteChar2",
    "PacketChDeleteChar4Reserved",
    "PacketChEnter2",
    "PacketChMakeChar",
    "PacketChMakeChar3",
    "PacketCzEnter",
    "PacketCzGangsiRank",
    "PacketCzMakeGroup",
    "PacketCzPcPurchaseItemlistFrommc",
    "PacketCzReqDisconnect2",
    "PacketCzReqOpenstore",
    "PacketCzReqnameall2",
    "PacketCzRequestChat",
    "PacketCzRequestMove2",
    "PacketCzRequestTime2",
    "PacketCzSsilistItemClick",
    "PacketCzUseItem2",
    "PacketCzUseSkill2",
    "PacketHcDeleteChar4Reserved",
    "PacketMapConnection",
    "PacketPing",
    "PacketZcAcceptEnter",
    "PacketZcAckReqnameall2",
    "PacketZcAid2",
    "PacketZcBroadcast4",
    "PacketZcCartEquipmentItemlist",
    "PacketZcCartEquipmentItemlist2",
    "PacketZcCartNormalItemlist",
    "PacketZcCartNormalItemlist2",
    "PacketZcEquipmentItemlist",
    "PacketZcEquipmentItemlist2",
    "PacketZcItemPickupAck",
    "PacketZcItemPickupAck2",
    "PacketZcNormalItemlist",
    "PacketZcNormalItemlist2",
    "PacketZcNotifyAct2",
    "PacketZcNotifyAct3",
    "PacketZcNotifyMapproperty",
    "PacketZcNotifyMoveentry",
    "PacketZcNotifyMoveentry2",
    "PacketZcNotifyMoveentry3",
    "PacketZcNotifyMoveentry4",
    "PacketZcNotifyMoveentry8",
    "PacketZcNotifyMoveentry9",
    "PacketZcNotifyNewentry",
    "PacketZcNotifyNewentry2",
    "PacketZcNotifyNewentry3",
    "PacketZcNotifyNewentry4",
    "PacketZcNotifyNewentry7",
    "PacketZcNotifySkill",
    "PacketZcNotifyStandentry",
    "PacketZcNotifyStandentry2",
    "PacketZcNotifyStandentry3",
    "PacketZcNotifyStandentry4",
    "PacketZcNotifyStandentry6",
    "PacketZcPcPurchaseItemlistFrommc",
    "PacketZcReqDisconnectAck2",
    "PacketZcReqTakeoffEquipAck",
    "PacketZcReqWearEquipAck",
    "PacketZcShowImage",
    "PacketZcSpriteChange",
    "PacketZcStoreEquipmentItemlist",
    "PacketZcStoreEquipmentItemlist2",
    "PacketZcStoreNormalItemlist",
    "PacketZcStoreNormalItemlist2",
    "PacketZcUseItemAck",
    "PacketZcUseskillAck",
    "UnusedPacketCzMerUpgradeSkilllevel",
    "UnusedPacketCzMerUseSkill",
];

struct Row {
    name: String,
    dir: Direction,
    both: bool,
    id: u16,
    variable: bool,
    base_len: usize,
    extra: usize,
    result: String,
    hash: String,
}

impl Row {
    fn input(&self) -> Vec<u8> {
        let len = self.base_len + self.extra;
        let mut buf: Vec<u8> = (0..len).map(|i| ((i * 31 + 7) & 0xff) as u8).collect();
        buf[..2].copy_from_slice(&self.id.to_le_bytes());
        if self.variable {
            buf[2..4].copy_from_slice(&(len as u16).to_le_bytes());
        }
        buf
    }
}

fn golden_rows() -> Vec<Row> {
    let mut rows = Vec::new();
    for line in GOLDEN.lines() {
        let c: Vec<&str> = line.split('\t').collect();
        let base = Row {
            name: c[0].to_string(),
            dir: Direction::ClientToServer,
            both: c[1] == "both",
            id: u16::from_str_radix(&c[2][2..], 16).unwrap(),
            variable: c[3] == "var",
            base_len: c[4].parse().unwrap(),
            extra: c[5].parse().unwrap(),
            result: c[6].to_string(),
            hash: c[7].to_string(),
        };
        let dirs: &[Direction] = match c[1] {
            "c2s" => &[Direction::ClientToServer],
            "s2c" => &[Direction::ServerToClient],
            _ => &[Direction::ClientToServer, Direction::ServerToClient],
        };
        for dir in dirs {
            rows.push(Row { name: base.name.clone(), dir: *dir, ..clone_row(&base) });
        }
    }
    rows
}

fn clone_row(r: &Row) -> Row {
    Row {
        name: r.name.clone(),
        dir: r.dir,
        both: r.both,
        id: r.id,
        variable: r.variable,
        base_len: r.base_len,
        extra: r.extra,
        result: r.result.clone(),
        hash: r.hash.clone(),
    }
}

fn kept(rows: Vec<Row>) -> Vec<Row> {
    let removed: HashSet<&str> = REMOVED_DUPLICATES.iter().copied().collect();
    rows.into_iter().filter(|r| !removed.contains(r.name.as_str())).collect()
}

fn fnv1a64(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in data {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn table() -> &'static [PacketInfo] {
    assert!(PACKETS.len() > 700, "PACKETS table is not generated ({} entries)", PACKETS.len());
    PACKETS
}

fn decode(dir: Direction, buf: &[u8]) -> Result<Box<dyn Packet>, DecodeError> {
    match dir {
        Direction::ClientToServer => parse_client_packet(buf),
        Direction::ServerToClient => parse_server_packet(buf),
    }
}

fn packet_len(dir: Direction, id: u16) -> Option<PacketLen> {
    match dir {
        Direction::ClientToServer => client_packet_len(id),
        Direction::ServerToClient => server_packet_len(id),
    }
}

fn lookup(name: &str, dir: Direction) -> &'static PacketInfo {
    table().iter().find(|p| p.name == name && p.dir == dir).unwrap_or_else(|| panic!("{name} missing from PACKETS"))
}

#[test]
fn every_packet_matches_golden_20120307() {
    table();
    let mut failures = Vec::new();
    for row in kept(golden_rows()) {
        let buf = row.input();
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            decode(row.dir, &buf).map(|mut p| {
                let name = p.name().to_string();
                p.fill_raw();
                let mut raw = p.raw().clone();
                if row.variable && raw.len() >= 4 {
                    raw.drain(2..4);
                }
                (name, format!("{:016x}", fnv1a64(&raw)), p.raw().clone())
            })
        }));
        let label = format!("{} {:?} extra={}", row.name, row.dir, row.extra);
        match outcome {
            Err(_) => failures.push(format!("{label}: panic")),
            Ok(Err(e)) => failures.push(format!("{label}: {e:?}")),
            Ok(Ok((name, hash, full_raw))) => {
                if name != row.name {
                    failures.push(format!("{label}: decoded as {name}"));
                } else if FIXED_WITH_LENGTH_FIELD.contains(&row.name.as_str()) {
                    let mut expected = buf[..full_raw.len()].to_vec();
                    let len = expected.len() as u16;
                    expected[2..4].copy_from_slice(&len.to_le_bytes());
                    for (_, offset) in BOOL_OFFSETS.iter().filter(|(packet, _)| *packet == row.name) {
                        expected[*offset] = (expected[*offset] == 1) as u8;
                    }
                    if full_raw != expected {
                        failures.push(format!("{label}: expected the input with its own length in bytes 2..4 and bools normalised"));
                    }
                } else if row.result == row.name && hash != row.hash {
                    failures.push(format!("{label}: hash {hash} != golden {}", row.hash));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{} mismatches: {:#?}", failures.len(), failures);
}

#[test]
fn client_table_decodes_own_packets() {
    table_decodes_own_packets(Direction::ClientToServer);
}

#[test]
fn server_table_decodes_own_packets() {
    table_decodes_own_packets(Direction::ServerToClient);
}

fn table_decodes_own_packets(dir: Direction) {
    let mut failures = Vec::new();
    for info in table().iter().filter(|p| p.dir == dir) {
        let mut packet = (info.new)();
        packet.fill_raw();
        match decode(dir, packet.raw()) {
            Ok(decoded) if decoded.name() == info.name => {}
            Ok(decoded) => failures.push(format!("{} decoded as {}", info.name, decoded.name())),
            Err(e) => failures.push(format!("{}: {e:?}", info.name)),
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn no_duplicate_id_per_direction() {
    let mut seen: HashMap<(u16, bool), &str> = HashMap::new();
    for info in table() {
        let client = info.dir == Direction::ClientToServer;
        if let Some(previous) = seen.insert((info.id, client), info.name) {
            panic!("id {:#06x} ({:?}) used by {} and {}", info.id, info.dir, previous, info.name);
        }
    }
}

#[test]
fn stale_band_ids_are_unknown_at_20120307() {
    table();
    for stale in [[0xa7_u8, 0x00], [0x64, 0x03], [0x85, 0x00], [0x72, 0x00]] {
        let mut buf = stale.to_vec();
        buf.extend_from_slice(&[0x11; 30]);
        let id = u16::from_le_bytes(stale);
        assert!(matches!(parse_client_packet(&buf), Err(DecodeError::UnknownId(got)) if got == id), "{stale:02x?}");
    }
}

#[test]
fn truncated_input_never_panics_for_any_packet() {
    let base_len: HashMap<(String, bool), usize> =
        golden_rows().into_iter().map(|r| ((r.name, r.dir == Direction::ClientToServer), r.base_len)).collect();
    assert!(matches!(parse_client_packet(&[]), Err(DecodeError::Truncated)));
    assert!(matches!(parse_client_packet(&[0xf3]), Err(DecodeError::Truncated)));
    assert!(matches!(parse_server_packet(&[]), Err(DecodeError::Truncated)));
    let mut failures = Vec::new();
    for info in table() {
        let mut packet = (info.new)();
        packet.fill_raw();
        let raw = packet.raw().clone();
        let required = match info.len {
            PacketLen::Fixed(_) => raw.len(),
            PacketLen::Variable => base_len[&(info.name.to_string(), info.dir == Direction::ClientToServer)],
        };
        for k in 0..raw.len() {
            let outcome = catch_unwind(AssertUnwindSafe(|| decode(info.dir, &raw[..k]).is_err()));
            match outcome {
                Err(_) => failures.push(format!("{} prefix {k}: panic", info.name)),
                Ok(false) if k < required => failures.push(format!("{} prefix {k}/{required}: decoded", info.name)),
                _ => {}
            }
        }
    }
    assert!(failures.is_empty(), "{} failures, first: {:#?}", failures.len(), &failures[..failures.len().min(10)]);
}

#[test]
fn random_input_never_panics() {
    let ids: Vec<(Direction, u16)> = table().iter().map(|p| (p.dir, p.id)).collect();
    let mut state: u64 = 0x2545_f491_4f6c_dd1d;
    let mut next = || {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (state >> 33) as u32
    };
    for _ in 0..20_000 {
        let len = (next() % 301) as usize;
        let mut buf: Vec<u8> = (0..len).map(|_| next() as u8).collect();
        let (dir, id) = ids[next() as usize % ids.len()];
        if len >= 2 {
            buf[..2].copy_from_slice(&id.to_le_bytes());
        }
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let _ = decode(dir, &buf);
        }));
        assert!(outcome.is_ok(), "panic on {dir:?} {buf:02x?}");
    }
}

#[test]
fn packet_len_table_agrees_with_structs() {
    let base_len: HashMap<(String, bool), usize> =
        golden_rows().into_iter().map(|r| ((r.name, r.dir == Direction::ClientToServer), r.base_len)).collect();
    let mut failures = Vec::new();
    for info in table() {
        let from_table = packet_len(info.dir, info.id);
        if from_table != Some(info.len) {
            failures.push(format!("{} {:?}: len table says {from_table:?}, PACKETS says {:?}", info.name, info.dir, info.len));
        }
        if let PacketLen::Fixed(n) = info.len {
            let expected = base_len[&(info.name.to_string(), info.dir == Direction::ClientToServer)];
            if n != expected {
                failures.push(format!("{}: fixed {n} != base_len {expected}", info.name));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
    assert_eq!(client_packet_len(0x00f3), Some(PacketLen::Variable));
}

#[test]
fn fill_raw_sets_packet_length() {
    let mut chat = (lookup("PacketCzPlayerChat", Direction::ClientToServer).new)();
    chat.as_any_mut().downcast_mut::<PacketCzPlayerChat>().unwrap().set_msg("hello world".to_string());
    chat.fill_raw();
    assert_eq!(u16::from_le_bytes([chat.raw()[2], chat.raw()[3]]) as usize, chat.raw().len());
    let mut notify = (lookup("PacketZcNotifyChat", Direction::ServerToClient).new)();
    notify.as_any_mut().downcast_mut::<PacketZcNotifyChat>().unwrap().set_msg("hello world".to_string());
    notify.fill_raw();
    assert_eq!(u16::from_le_bytes([notify.raw()[2], notify.raw()[3]]) as usize, notify.raw().len());
    assert!(notify.raw().len() > 8);
}

#[test]
fn packetver_const_matches_config_template() {
    let marker = "\"packetver\":";
    let at = TEMPLATE_CONFIG.find(marker).expect("packetver in config.template.json") + marker.len();
    let digits: String = TEMPLATE_CONFIG[at..].trim_start().chars().take_while(|c| c.is_ascii_digit()).collect();
    assert_eq!(PACKETVER, 20120307);
    assert_eq!(digits.parse::<u32>().unwrap(), PACKETVER);
}

#[test]
fn removed_duplicate_packets_are_not_generated() {
    let table = table();
    assert!(table.iter().any(|p| p.name == "PacketCzRequestMove"));
    let present: Vec<&str> = REMOVED_DUPLICATES.iter().copied().filter(|n| table.iter().any(|p| p.name == *n)).collect();
    assert!(present.is_empty(), "{present:?}");
}
