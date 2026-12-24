mod common;

use common::{fnv1a64, parse_in, synthetic};
use packets::{DecodeError, Dir};

const GOLDEN: &str = include_str!("golden_20111102.tsv");

const CHANGED_BY_DESIGN: [(&str, &str, &str); 7] = [
    ("7200", "PacketCzUseSkill", "PacketCzEnter"),
    ("8c00", "PacketCzReqname", "PacketCzRequestChat"),
    ("3804", "PacketCzUseSkill", "PacketCzUseSkill2"),
    ("5f03", "PacketCzRequestMove", "PacketCzRequestMove2"),
    ("8302", "PacketZcAid", "PacketMapConnection"),
    ("6803", "PacketCzReqname", "PacketCzReqnameall2"),
    ("6003", "PacketCzRequestTime", "PacketCzRequestTime2"),
];

fn id_bytes(hex: &str) -> [u8; 2] {
    [u8::from_str_radix(&hex[0..2], 16).unwrap(), u8::from_str_radix(&hex[2..4], 16).unwrap()]
}

#[test]
fn every_packet_matches_golden_20111102() {
    let mut mismatches = Vec::new();
    let mut checked = 0;
    for line in GOLDEN.lines().filter(|line| !line.is_empty()) {
        let cols: Vec<&str> = line.split('\t').collect();
        let [name, dir, id, kind, base_len, extra, old_result, old_hash] = cols[..] else {
            panic!("bad golden line: {line}");
        };
        if name.starts_with("UnusedPacket") {
            continue;
        }
        let variable = kind == "var";
        let len = base_len.parse::<usize>().unwrap() + extra.parse::<usize>().unwrap();
        let buf = synthetic(id_bytes(id), len, variable);
        let dirs = match dir {
            "c2s" => vec![Dir::ClientToServer],
            "s2c" => vec![Dir::ServerToClient],
            _ => vec![Dir::ClientToServer, Dir::ServerToClient],
        };
        for dir in dirs {
            checked += 1;
            let outcome = parse_in(dir, &buf);
            if old_result == "PANIC" {
                continue;
            }
            if old_result == "Unknown" {
                if !matches!(outcome, Err(DecodeError::UnknownId(_))) {
                    mismatches.push(format!("{name} {dir:?} {id}: expected UnknownId"));
                }
                continue;
            }
            let mut packet = match outcome {
                Ok(packet) => packet,
                Err(error) => {
                    mismatches.push(format!("{name} {dir:?} {id}: decode failed with {error:?}"));
                    continue;
                }
            };
            let changed = CHANGED_BY_DESIGN.iter().find(|(changed_id, old, _)| *changed_id == id && *old == old_result);
            if let Some((_, _, new_name)) = changed {
                if dir == Dir::ClientToServer && packet.name() != *new_name {
                    mismatches.push(format!("{name} {dir:?} {id}: expected {new_name}, got {}", packet.name()));
                }
                if dir == Dir::ClientToServer {
                    continue;
                }
            }
            if packet.name() != old_result {
                mismatches.push(format!("{name} {dir:?} {id}: expected {old_result}, got {}", packet.name()));
                continue;
            }
            packet.fill_raw();
            let mut raw = packet.raw().clone();
            if variable && raw.len() >= 4 {
                raw.drain(2..4);
            } else if raw.len() >= 4 && raw[2..4] == (raw.len() as u16).to_le_bytes() {
                raw[2..4].copy_from_slice(&buf[2..4]);
            }
            let hash = format!("{:016x}", fnv1a64(&raw));
            if hash != old_hash {
                mismatches.push(format!("{name} {dir:?} {id}: hash {hash} != golden {old_hash}"));
            }
        }
    }
    assert!(checked > 900, "golden file produced only {checked} checks");
    assert!(mismatches.is_empty(), "{} golden mismatches, first: {:#?}", mismatches.len(), &mismatches[..mismatches.len().min(15)]);
}
