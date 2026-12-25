use packets::packets::{
    PacketCzReqMakingItem, PacketCzReqMakingItem2, PacketZcItemPickupAck, PacketZcNotifyMoveEntry, PacketZcNotifyStandEntry,
    PacketZcSkillInfoList,
};

#[test]
fn renamed_packets_keep_their_ids() {
    assert_eq!(PacketZcItemPickupAck::PACKET_ID, 0x02d4);
    assert_eq!(PacketZcSkillInfoList::PACKET_ID, 0x010f);
    assert_eq!(PacketZcNotifyStandEntry::PACKET_ID, 0x0915);
    assert_eq!(PacketCzReqMakingItem::PACKET_ID, 0x018e);
    assert_eq!(PacketCzReqMakingItem2::PACKET_ID, 0x025b);
    assert_eq!(PacketZcNotifyMoveEntry::PACKET_ID, 0x0856);
}
