use packets::packets::Packet;
use packets::{PACKETS, PACKETVER};

use crate::server::boot::check_packetver;
use crate::server::model::session::SessionRecord;
use crate::server::request_handler::is_time_request;

fn new_packet(name: &str) -> Box<dyn Packet> {
    let info = PACKETS.iter().find(|p| p.name == name).unwrap_or_else(|| panic!("{name} missing from PACKETS"));
    (info.new)()
}

fn empty_record() -> SessionRecord {
    serde_json::from_str(r#"{"session_id":1,"char_id":null,"map_name":"prontera","position":{"x":1,"y":2,"dir":3},"entries":[]}"#).unwrap()
}

#[test]
fn packetver_mismatch_is_rejected_at_boot() {
    assert!(check_packetver(20120307).is_err());
    assert!(check_packetver(PACKETVER).is_ok());
}

#[test]
fn session_record_round_trips_raw_bytes() {
    let packet = packets::parse_client_packet(&[0x64, 0x03, 0x11, 0x22, 0x33]).unwrap();
    let record = empty_record();
    record.record(7, packet.as_ref());

    let json = serde_json::to_string(&record).unwrap();
    let mut restored: SessionRecord = serde_json::from_str(&json).unwrap();
    let entries = restored.entries.get_mut().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].packet_name, "PacketCzRequestMove");
    let replayed = entries[0].packet().expect("recorded packet decodes");
    let request_move = replayed.as_any().downcast_ref::<packets::packets::PacketCzRequestMove>().unwrap();
    assert_eq!(request_move.dest, [0x11, 0x22, 0x33]);
}

#[test]
fn old_session_dump_entry_is_ignored() {
    let json = r#"{"session_id":1,"char_id":null,"map_name":"prontera","position":{"x":1,"y":2,"dir":3},"packetver":20120307,
        "entries":[{"time":1,"packet_id":"0x364","packetver":20120307,"packet_name":"PacketCzRequestMove","data":{"dest":[1,2,3]}},
                   {"time":2,"packet_id":"0x364","packet_name":"PacketCzRequestMove","raw":[100]}]}"#;
    let mut record: SessionRecord = serde_json::from_str(json).unwrap();
    let entries = record.entries.get_mut().unwrap();
    assert!(entries[0].packet().is_none());
    assert!(entries[1].packet().is_none());
}

#[test]
fn time_request_variants_are_answered() {
    assert!(is_time_request(new_packet("PacketCzRequestTime").as_ref()));
    assert!(is_time_request(new_packet("PacketCzRequestTime2").as_ref()));
    assert!(!is_time_request(new_packet("PacketPing").as_ref()));
}
